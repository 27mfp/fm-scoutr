# The live game

The live game tools control Football Manager 27 through FmAgent. Scoutr's **Manage** view
and `fm-mcp` use the same Rust engine. See the [installation guide](../install.md) for setup
and the [MCP guide](../mcp.md) for client requests.

## Stack

```
MCP client ──stdio──> fm-mcp ────┐
                                  ├─> shared tools ─┬─> fm-core (save files)
Scoutr Manage ──in-process───────┘                  ├─> FmAgent (TCP)
                                                     └─> linux_ui.py (desktop fallback)
```

The server is `crates/fm-mcp`, a Rust MCP server over stdio: JSON-RPC 2.0, one object per line,
stdout reserved for protocol traffic and diagnostics on stderr.

```sh
cargo run -p fm-mcp
```

Use `tools/list` for the current tool names and argument schemas. Game examples below use
`apply: true` to commit a write. The default `apply: false` previews it. See
[preview and apply](../mcp.md#preview-and-apply).

## Save files

`fm-core` opens a save directly and decodes its container, metadata and tables. No game install,
scripting runtime or injected code is involved. There are 29 `save_*` MCP tools: core career
reads (`save_list`, `save_squad_list`, `save_squad_analyze`, `save_tactics_read`, `save_next_match`,
`save_finances_read`, `save_facilities_read`, `save_training_read`, `save_squad_planner_read`,
`save_transfers_search`, `save_staff_list`, `save_staff_search`, `save_youth_and_loans_list`, plus
the fog-on-safe `save_competition_rankings` and `save_match_depth_read`), raw table access, catalog
operations, backups and verified patches.

Use `save_tables_list` to discover the 32 native tables and `save_table_read` for bounded
pages. The `save_catalog_*` tools import, list, page and compare committed snapshots in a
caller-supplied catalog. The `save_backup_*` tools reuse the reader's backup and restore checks.
`save_patch` and `save_bulk` write a verified copy to a new path and require a new journal.
`save_undo` checks that journal and writes another copy.

Saves are searched under `Sports Interactive/Football Manager <n>` in the local `games/` folder and
in the Steam cloud folder `cloud/games/`. A Proton install keeps both inside its prefix, one per
Steam app id across the primary Steam root and any secondary libraries declared in
`steamapps/libraryfolders.vdf`, so the search walks `compatdata/*/pfx/drive_c/users/*/Documents`
and the `AppData/Local` cloud location. Native Linux (`~/Documents` and `~/.local/share`), macOS
(`~/Documents` and `~/Library/Application Support`), and Windows (`$USERPROFILE/Documents`,
`OneDrive/Documents`, and `$USERPROFILE/AppData/Local/.../cloud/games`) are probed the same way.
The game defaults to cloud saves, so `cloud/games` is usually the one that is current.

`FM_SCOUTR_SAVES` replaces the search with a list of directories, separated the way the platform
separates `PATH` entries:

```sh
FM_SCOUTR_SAVES=$HOME/Games/saves:$HOME/Games/backup cargo run -p fm-mcp
```

## Game bridge

The bridge is a TCP listener on `127.0.0.1:27127`, one JSON object per line:

```json
{"id":7,"op":"ping"}
{"id":7,"ok":true,"result":{...}}
```

A failure replies `{"id":7,"ok":false,"error":"..."}`. `id` and `op` are required; the rest of the
request is op-specific. The client in `crates/fm-mcp/src/game/bridge.rs` is generic: a new op needs no
change on the Rust side. Today it exposes `ping` (no MCP tool of its own; `server_status` and
`game_state` cover it), `dump_ui` (`game_ui_tree`), `reference_fields` (`game_debug_reference_fields`, the property-vocabulary
discovery instrument), `interop_event_ids` (read-only `InteropEventIDs` name → numeric id lookup
used by discovery), `club_values` (`game_club_values`, named live values of the club), the
inbox reader (`game_inbox_list`, `game_inbox_read`, `game_inbox_options`, `game_inbox_respond`,
`game_debug_inbox_fields`), `continue_game` (`game_continue`, the game's own Continue button)
and `board_requests` (`game_board_requests`, the club's live board requests). `tactics_set` (`game_tactics_set`) writes formation and
mentality onto the live tactic, verified by the game's own read-back; `game_open_panel` opens a
loaded game screen (e.g. `FullScreenTeamSelection`) through the game's own tab event;
`game_quick_pick`, `game_lineup_set` and `game_lineup_clear` are composed in Rust
(`crates/fm-mcp/src/game/lineup.rs`) on the `send_event` bridge primitive, and each is confirmed by
reading the selection back: the quick pick by eleven filled pitch slots, a slot pick by the player
showing in it, a clear by nobody holding the slot. `game_people` lists the persons
the open screens have bound. `game_team_sheet` reads the team selection's player table by name (the
eleven, the bench, the players left out, with shirt number, positions and status badge such as
`NIn`, not registered) and joins each selected pitch row to its identity by the table's position
order (it sorts the eleven by the slot's `Position`, not by selection index) and each bench row by its
"S{n}" label (`crates/fm-mcp/src/game/team_sheet.rs`). `game_roles_read` and `game_role_set`
(`crates/fm-mcp/src/game/roles.rs`, plan 008) read and set a **tactical role** per **selection
slot** and **phase**, from the team selection screen, whichever tactic is active. The read decodes
each slot's `IPRole`/`OOPRole` from `squad_read` to the name in the game's `FM.UI.InPossessionRole`
or `FM.UI.OutOfPossessionRole` flags enum. The constants were read from
`BepInEx/interop/FM.UI.dll` with `System.Reflection.Metadata` (REA lists the names but not the
values), so a new build regenerates them the same way. The set presses the slot's "Função CPB" or
"Função SPB" cell, which opens `PlayerInstructionRoleEditCard`:

- The cells sit deeper than `ui_find`'s depth limit from the root, so they are searched under the
  table. The table's rows are sorted by position, not by selection index: goalkeeper, defenders,
  wing-backs and defensive midfielders, midfielders, attacking midfielders, strikers, each band
  right to left, and within a central position the right-sided one first. The tool sorts the
  slots' `Position` masks the same way, and refuses when two slots share a position.
- The card's radios are labelled by an `SIText` named `TacticalRole`. The label is matched
  ignoring case and accents; the enum name is accepted only when the card's Portuguese label maps
  to it. Every reply carries the enum name read back.
- The scope is the card's `PositionButton` ("Posição", everyone in that position) or
  `PersonalisedButton` ("Personalizado", that player only). After a scope press the radios show
  the old role for under a second, so the tool closes and reopens the card before choosing.
- The change goes through no game event, so it is confirmed by reading `squad_read` back, and
  any other slot that changed is reported under `also_changed` and put back. The card is closed
  on every path.

A signing's message ("<player> assina pelo Houston") asks
for **squad registration** and a **squad number**: `game_squad_register` (on the
`SquadRegistrationCard` its "Inscrição do Plantel" action opens) and `game_squad_numbers_set` (on
the `SquadNumbersTool`, from "Atribuir Numeração" or the squad screen's "Equipa Principal" menu,
"Numeração") find each row by name in the virtualised table, write it at that scroll offset and
read the same row back, then send the list through the screen's confirmation dialog
(`crates/fm-mcp/src/game/registration.rs`). A new signing arrives ticked, so only sending the list
answers his message. `game_manager_profile_create`, `game_new_career`,
`game_new_career_club`, `game_new_career_advanced` and `game_new_career_begin` create a profile and a new career on the
`ui_*` primitives (below). `game_launch` starts the game and waits for the bridge, and
`game_state` (`main_menu`, `in_game`, `in_match`, `not_ready`, `is_live_match`, plus the open panels) is the poll between
launch, load and screens. `ui_bindings` (`plugin/Primitives/UiBindings.cs`) inspects live UI
bindings (up to depth 3, `limit` 1..500, `subtabs: true` for `FMSubtabActionEntry` `ActionID`s,
`ActionResponseValue` FourCCs, and `EventToPluginContext` `event_id`/`event_name` for event-driven
buttons via `ui::buttons_by_event`). `game_tactic_effectiveness_read` uses `ui_bindings` to read
team `TacticalEffectiveness`, tactic picker slots and per-slot role fit stars directly from
`TacticalPlannerTool` without clicking dropdowns (fog-on safe). Every `read_only: false` tool goes
through `write_guard.rs`: `apply` defaults to `false` (dry-run preview), batch writes
(`game_squad_register`, `game_squad_numbers_set`, `game_career_manage` `apply_all`,
`game_advice_apply`) enforce `expect` against `planned_count`, and non-match-day `game_*` writes
fail closed whenever `game_state.is_live_match` is true. `lineup_read` reports the players in the tactics screen's pitch
records under `pitch` and keeps the bound tactic's property-channel results at the top level.
Each source reports a null filled count when occupancy is unknown. The plugin publishes no pitch records on the first open of the screen after a tactic change (any tactic), so then `pitch` is built from `squad_read` (`source: "squad_read"`, the plugin's note in `bridge_note`). `save_game` (`game_save`)
is the game's own save; `event_log_start`,
`event_log_read` and `event_log_stop` are one MCP surface (`game_event_log`) that starts, drains and
stops the passive observer of every event the game dispatches.

FmAgent is a BepInEx 6 C# plugin running inside the game. It services bridge requests on the
game's own thread. `FM_BRIDGE_PORT` sets the listener port in the game's environment.

`FM_BRIDGE_ADDR` points the client at another address:

```sh
FM_BRIDGE_ADDR=127.0.0.1:27128 cargo run -p fm-mcp
```

### New manager profile and career

`game_manager_profile_create` walks the game's profile wizard from the main menu, and
`game_new_career` starts a career with a **manager profile** and stops on the quick start's
"choose a team" screen (`GameCreationQuickStart`). Both are composed in Rust
(`crates/fm-mcp/src/game/profile.rs`) on the `ui_find`, `ui_press` and `ui_set_value` primitives.
Anchors are element names, never translated text; the panel names come from `open_panels`.

Every choice the caller leaves out is drawn from a seeded RNG (`seed` is in the reply, so a run can
be repeated). Choices are labels in the game's language, matched case-insensitively, and a wrong one
is refused with the options seen. The flow:

1. The profiles button (`manager-button-container`), then `AddNewManagerButtonNewGame` opens
   `ManagerCreationScreen`. `game_state` reports `main_menu` before the buttons are drawn, so the
   button is waited for.
2. A preset appearance, then confirm. The confirm is disabled until a preset is pressed, and
   confirming while the 3D avatar is still loading crashed the game natively, so the tool waits
   3 s before both presses. That wait is a workaround, not a signal.
3. Name, pronoun and date of birth. The date is the `DateSelectorWidget`'s calendar: the year
   and month lists under `MonthandYearBar`, then a `DayCell` counted from the grid's first "1"
   (the grid opens with the previous month's tail), then `confirmButton`; `dateSelectedText` is
   read back.
4. Nationality, language and birthplace (country → initial → city): nested `SIDropdown`s, opened
   with `ShowDropdown()`, rows reached by scrolling the virtualised list. A nested list reuses the
   path of the one it replaces, so a list counts as open when its path or its labels are new.
5. The favourite club (`favourite-club-dropdown`, an `FMSearchableCombobox`): its button opens
   continent → nation → men's or women's football → initial → club, after two leading rows ("none
   selected", "recent teams"). A nation with few clubs (South Africa) skips the initials and lists
   the clubs at once; the list counts as initials only when every label is one character, because
   opening the child of a club row throws in `SIDropdown.ShowDropdown`. Typing into its search
   field filters nothing.
6. Playing career and qualification as radio pages. The technical role page is an area radio;
   every area but "none" then needs the job in its row (the enabled `SIDropdown` under
   `RoleOptionsContainer`) and `ReputationRankDropdown`, and its counter reads 2/2.
7. Three styles and two personality traits as checkbox pages (`SelectionText` counts them).
8. The summary page is read back: the reply's `attributes` are the `coaching-attributes` and
   `mental-attributes` lists, label to level.

`game_new_career` selects the named profile (refused with the list when absent, or when the first
name is shared), presses "start new career" under `newGameSelection`, and sends a submit event to
`main-container` inside `QuickStartTilePanel`. A full profile run takes one to two minutes.

From the team choice screen the career is finished in two calls and saved with `game_save`:

1. `game_new_career_club` first sets the nation when one is asked for: the `SIDropdown` under
   `ClubSectionLHS` lists continents, each opening its nations, and a nation given without a
   continent is looked for in each. The league is a radio under `LeagueSelectionScroll`,
   confirmed by the grid's header (`Description` under `TopBlock`). The club named, or a random
   one, comes from the `ClubName` texts under `GridSelector`. The tile's `SIButton` ignores a press; the submit goes to
   the `NavigatableVisualElement` two levels above the name. `GameStart` loads the database, and
   the game setup screen (`GameCreationGameSummaryScreen`) names the club under `ClubInfo`, which
   is the read that confirms the choice. Its next button (under `NavButtons`) returns to the
   profile screen, where the profile is still selected, and the start game button under
   `RightSideButtons` opens `GameCreationLoadingScreen`.
2. Creating the world took between 50 s and five minutes. The screen then shows a `continue-button`
   ("Iniciar Carreira"), and `game_new_career_begin` presses it (waiting up to `wait_seconds`),
   then waits for `phase` `in_game`.
3. For custom leagues and database options instead of Quick Start, `game_new_career_advanced` drives
   Advanced Career Setup from `GameCreationStartJourneyScreen`: selecting or deselecting playable
   nations, choosing database size and start date, and toggling advanced options; `apply: false`
   inspects the setup without creating the world.
   - The nations table has two league tabs, `SIButton`s under `MansOption` and `WomansOption`. The
     one showing carries the class `buttongroup__button--active`, and each tab keeps its own table.
   - A nation that plays only the other tab's leagues still lists, with "Nenhuma" / "None" as its
     league and a disabled remove button (E.U.A. on the men's tab of a default world). The dry run
     reads both tabs into `leagues`.
   - The remove button on one tab drops only that tab's leagues while the other tab keeps some;
     once none are left it removes the whole nation from both tabs. Adding a nation turns on its
     men's and its women's leagues.
   - `deselect_nations` removes a nation on every tab where it plays. `deselect_mens_leagues` and
     `deselect_womens_leagues` drop one gender's leagues. A tab that still refuses after another
     tab's removal (the nation is still playable there) is a `precondition_failed` naming it, not a
     deselected nation. `nations` counts a nation as selected when either tab plays it and adds
     the rest through `AddNationsModal`; the table's buttons only remove. In the 2026-12-09 world, removing the
     women's leagues of England and the USA moved the start from 29/12/2025 to 13/7/2026.
4. Once Advanced Setup has loaded its database, the game reports `phase: in_game` (flow
   `AddingHumanManager`) with `GameCreationAdvancedSetupChooseTeamScreen` open; no career exists
   yet, and `game_new_career_begin` refuses there. `game_new_career_club` drives this screen:
   - It shows the `ClubTabButton` tab, if needed.
   - The league dropdown is the `SIDropdown` under `SelectedleagueDropdown` /
     `AdvancedSelectionClubSetter`. Its header shows the current choice: `NationName`, `CompName`
     and the gender under `GenderSwitch`. The list drills nation → "Homens" / "Mulheres" (`gender`)
     → competition, each level through a `ChildDropdown`. The gender level is told by its
     structure (every row opens a nested list; competitions are leaves), and a row's gender by its
     label through `label_ids.rs`, falling back to men's listed before women's. A nation with one
     gender row (E.U.A. in a world with only its women's leagues) takes that row. Left out, the
     gender is the header's while the nation stays and men's when it changes; the read back checks
     the header's gender as well as its nation and competition.
   - The club table and the nations table keep their scroll offset between reads, so every scan
     first sets the scroll view to 0.
   - The clubs are a streamed table: the names are `primary-text` under `ClubLink`, and a club is
     selected by its row's radio `Toggle`; pressing the row, or the disabled `ClubButton`, does
     nothing. The choice is confirmed by the `text` under `ClubSelected` / `IconAndName`.
   - `ClubNext` leads to the profiles screen, where the start game button sits under
     `newGameSelection` / `RightSideButtons` and opens `GameCreationLoadingScreen`. From there
     `game_new_career_begin` works as after the quick start.
   - Proven live on 2026-12-09 with Inglaterra, Premier League and Arsenal: the career opened on
     Mon 13/7/2026.

Live (2026-11-30), fresh boot in the isolated session, MCP calls only: a random profile
("Bernardo Quaresma", Montserratian, born in Jacó) came back with nine coaching and five mental
attributes; `game_new_career`, then `game_new_career_club` with no club drew Real Salt Lake and
the setup screen confirmed it; `game_new_career_begin` opened the career 50 s later, and
`game_save` wrote `Bernardo Quaresma - Real Salt Lake.fm` (47 MB). From boot to save: 3 min 20 s.

Live (2026-12-01), same session: a random profile drew a birth date of 1952-08-18, Suíça → Aarau
as favourite club and Árbitros e Oficiais de Jogo → Árbitro assistente → Amadora as technical
role. A profile with every choice given (born 1985-03-14 in Braga, Benfica as favourite club,
Técnica → Treinador Adjunto → Reconhecido Localmente) came back with each choice as asked;
`game_new_career_club` with Portugal, Liga Portugal and Benfica confirmed "Começar a treinar o
Benfica", the world was ready in under a minute, and `game_save` wrote `Vasco Pereira - Benfica.fm`
(45 MB). A wrong label is refused with the game's options, but the wizard stays open on that
page: the game has to be restarted, or the wizard closed by hand, before the next profile.

### Named saves for repeatable tests

`game_save_as` writes the open career to a new save through the FM menu's "Gravar Jogo Como": it
sets the save browser's name field, presses "Gravar" and returns once the browser and the
`ApplicationProgressPanel` are gone and the file is on disk. It refuses a name any save on this
machine already has, because the overwrite question is not mapped and the folders hold other
careers' saves. `game_load_save` goes through "Carregar Jogo". When there is progress since the last
save, the game first asks "Deseja gravar o jogo antes de carregar outro jogo?" and the tool answers
"Não". "Sim" does not save in place; it opens the save browser on the career's own name, which would
be a save over an existing file and is not mapped. To keep the progress, call `game_save` first. The
tool then selects the row whose name is exactly the one asked for
("Tiago Ramos - Houston" is part of "Tiago Ramos - Houston teste"), and requires the details pane
(`FileSummaryDetails`) to name that row before it presses "Carregar". The load passes through
`LoadGameLoadingScreen`, then `in_game` for a moment (the old career), then `main_menu`, then
`in_game`, so the tool waits for the phase to leave `in_game` before it trusts it again. At the main
menu it refuses and points to `game_load_career`.

The load list is a `StreamedTable`, and its rows take neither a press nor a submit event. `ui_press` on
a row's `SelectionCell` calls the table's own `StreamedListView.SetListSelection` with the cell's
`SelectionIndex`, and that enables "Carregar".

A loaded save is also where the career's saves go, `game_save_as` included. Observed on this install
with its autosave settings: autosaves wrote to the loaded save's name and shifted the older copies to
`(v02)` and `(v03)` (**save rotation**), so a fixture that is played on did not survive three
autosaves. Load the fixture, then `game_save_as` a working name before you advance; a `game_save`
after that wrote the working file and "last save overwrite backup", and left the fixture as it was. If the row is not among the bound
rows, the tool scrolls the list, but that path has not run live yet. With twelve saves the list
scrolls (its `SIScrollView` max read 208) yet binds all twelve rows, so the row is found without a
scroll: "auto save (v02)", row 7 of 12 and below the fold, loaded that way (title bar 17/5/2026).
The details-pane check makes a wrong row fail rather than load. The load browser has no
"Cancelar". When it is already open the tool opens it again from the FM menu, and that works.

Live (2026-12-01, Houston): `game_save_as` wrote "Tiago Ramos - Houston fixture" (78 MB, in-game
date 2026-05-10) and refused the same name again. `game_load_save` loaded "Tiago Ramos - Houston
teste" (2026-06-21) from it in 10 s and loaded the fixture back. The title bar read 10/5/2026, and
with progress unsaved the reply carried the save question and its "Não". "auto save (v03)" was
selected from row 5 the same way.

### Playing on: the inbox, the induction and match day

Composed in Rust on the same primitives: `crates/fm-mcp/src/game/career.rs` (`game_advance`,
`game_inbox_open_action`, `game_meeting`, `game_tactic_create`, `game_set_pieces_setup`) and
`crates/fm-mcp/src/game/match_day.rs` (`game_match_play`) and `crates/fm-mcp/src/game/advice.rs`
(`game_inbox_view`, `game_advice_apply`). Shared moves (find, press, wait, strip the
labels' rich text) are in `crates/fm-mcp/src/game/ui.rs`.

- `game_advance` presses continue up to `days_or_times` times. In a message state it answers only press
  conferences (a message with an "Ir à Conferência de Imprensa" option, whose one silent option is
  "Enviar Adjunto"; the pre-match one comes in `Messages`, the post-match one holds the game in
  `PressConference`), marks everything read (`MarkAllReadEnabled`), and stops on
  an **inbox blocker** with the tool to call next, or on match day. Every other message with
  options is a decision the caller makes: live (2026-12-01) the former first-silent rule answered
  "Cancelar" on an agreed sale, "Rejeitar todas as propostas restantes", and "Rejeitar" to players
  asking to talk. A new (unread) decision stops the run even when the game would go on without it,
  with its options and the run's other decisions in `decisions` (re-indexed by id, and named in
  `next_step`, because they are all marked read at once); once read it stops a later run
  only if the game is held on it, so calling again without answering leaves it to the game. Messages with no options at all (match reports, staff recommendations, press
  questions) are left unanswered: they clear when read. When every message is read already the
  mark-all-read control is disabled and is not pressed. A continue whose day runs past the
  plugin's 10 s settle (a match round) is a wait, not an error. The post-match press conference
  holds the game in its own flow state, `PressConference`, which counts as a message state: its
  message answers silently ("Enviar Adjunto"), and the inbox is opened by its tab, because the
  title-bar button then reads "Ir à Conferência de Imprensa" and would open the conference.
  In `NeedAction` and `PressConference` the message holding the game may already be read, so read
  messages still count as pending there; the blocker named is the one with `priority` (an injury,
  a press conference), a flag the plugin binds only in detailed rows. Just after a match day the
  game can report `Messages` with nothing pending and move on a moment later, so that state gets
  the mark-read wait before it is reported as a hold. An incoming offer (a message whose options
  include "Ver Prop.") is never answered silently, though its "Rejeitar" and "Aceitar" are silent
  replies: it is a blocker that names `game_trade_offer` with the message's index. A blocker's
  index is read again by the message's id just before the reply, and the id stays on the blocker
  and on each listed decision: it is the stable handle `game_trade_offer` takes as `message_id`
  (from #144 until 2026-12-07 the re-indexing removed it, and the app's **Review offer** reads
  the id from the blocker). Messages can arrive while the
  messages are answered and marked read, and they shift the list: live (2026-12-01) "Negócio de
  Lawrence Ennali cancelado" arrived on top, and the injury the advance had named as message 0
  was message 1.
- A day that outlasts the server's wait ends the run with `stopped: busy`; it is not a decision.
  Wait until `game_state` reads `is_processing: false` and advance again by the days left.
  Live (2026-12-07), two runs with `answer: press_conference`
  ended in errors rather than a stop: after "Participar" on "Prazo-limite para transferências é
  hoje" the next advance failed with "the complete inbox was not delivered by the game", and a
  later one, after two matches, with "the game did not finish the request in time". Both are the
  plugin's inbox reader timing out: it waits on the game's frames and data channels, which a busy
  game holds back. `inbox_list` and `inbox_options` are now read up to four times (a response is
  never repeated), and if every read is late Advance stops `busy` with `inbox_error`; a blocker
  already found survives a late re-read. Live (2026-12-08), after "Participar" on the same
  decision, six advances in a row went on with no error (the first took 127 s) and the game opened
  `NewsTransfersHubSite`.
- With the instant result, the team selection stays open beneath the game's processing overlay
  until the result is in, so `game_match_play` waits up to `SIMULATE_TRIES` for the stage to move
  past the start dialog instead of `WAIT_TRIES` (six simulated matches over two runs live on
  2026-12-07, where the shorter wait had failed with "the flow moving on from start_dialog did not
  happen").
- `game_inbox_view` opens a message and reads it as the inbox screen draws it: the texts under
  `MessageAttachments` in screen order, once two reads agree. `game_inbox_read` reads the game's
  record of the message instead, which holds only the first paragraph; the substance is in the
  attachments: a post-match analysis (xG per side, the summary, "Conclusões Importantes", the top
  performer), a scouting update (33 recommended players with age, club, position, estimated value
  and grade), a report. A **staff advice** card is parsed into items: the card's `TopicLabelText`
  and provider, then per `ActionsList` a group heading, and per item the subject (`primary-text`
  under `IsPlayer` or `IsNonPlayer`), its description, the advice and the action
  (`SuggestionActionButtonLabel`). `game_advice_apply` presses the actions that apply at once (under
  `SuggestionActionButtonServerProcess`) and confirms each by the row's `SuggestionActionedText`
  ("Treino definido", "Tarefa adicionada"; for a trait to train the game shows the action's own
  label again). Live (2026-12-01) the training advice set Héctor Herrera's individual focus to
  "Resistência", as the training screen's `TeamIndividualTrainingTool` then showed. A tactical
  advice card ("Conselho táctico", 11 items read live) names the team as the subject of its
  mentality and team-instruction items (`text` under `TeamVisible`) and players for its
  opposition instructions; its actions, "Aplicar no próximo jogo" (`text` under
  `SuggestionActionButtonVisible`/`TacticsCategorySwitch`), apply at once too: pressed live
  (2026-12-01, before Minnesota) the row gave way to "Instrução adicionada", and `game_advice_apply` on the mentality item
  turned the tactics screen's mentality from "Positiva" to "Equilibrada" ("Alterar Mentalidade").
- `game_inbox_open_action` opens a message in the inbox and presses one of its action buttons (the
  `Title` texts under `PortalMessagesToolActionBar`). The portal's overview shows a second copy of
  the message list whose rows open nothing; only headlines under the `PortalMessagesTool` panel
  element count, and the panel can be listed in `open_panels` while the overview is what shows.
  Headlines carry rich text (`<link="0"><style="Norml">Houston</style></link>`), stripped before
  matching. Some actions ask first: "Usar equipa sugerida" on a team selection recommendation
  opens `GenericModalDialog` ("Tem a certeza que pretende utilizar a equipa sugerida por Juan
  Guerra?", `dialog-title` and `dialog-description`), whose buttons' `text` sit under
  `si-visible-primary` ("Sim") and `si-visible-secondary` ("Não"). With `apply: true`, the tool
  answers yes by default, or no with `dialog_accept: false` (default `apply: false` previews
  without pressing the action), waits for the dialog to close and returns the question (live
  2026-12-01, the Orlando City recommendation). Outside the message states (`CanContinue`, on the training screen) the inbox tab
  event opens nothing and the title-bar button would continue the game, so the inbox tools open
  it as a manager does: the menu bar's `PortalButton`, then the secondary tab (under
  `SecondaryTabsList`, nameless) whose label matches the heading of the portal's `Messages` tile,
  compared without case ("MENSAGENS" against "Mensagens"). From a player report the menu bar shows
  icons only, so the button's `SIButton` is pressed instead of its hidden label; a narrow window
  draws the portal without the `Messages` tile, and the messages tab is then the second, after the
  overview (live 2026-12-01). The headline list is virtualised (about
  14 rows drawn, in the inbox's order): the drawn window is placed by its run of titles, since one
  title can repeat ("Lista de Dispensados da MLS" weekly), and the list's `SIScrollView` is scrolled
  until the window holds the message. Live (2026-12-01) this opened message 20 of 40 and the older
  of two "Lista de Dispensados da MLS".
- `game_tactic_create` walks `TacticalPlannerCreateNewTactic`: style (radios under
  `tac-styles-options`), in-possession and out-of-possession formation (`ip-formation`,
  `oop-formation`), each page's next button under `ip-vis`, `oop-vis`, `confirm-vis`. A row's label
  is its SIText named `title`; a suggested formation also carries a "Sugerido" badge named `title`
  under `suggested-visible`, which is skipped. The induction opens the wizard by itself. Once the
  club has a tactic the screen opens on it, and the wizard is behind the tactic picker
  (`tactics-picker`): the `SIDropdown` beside the element named `Add` opens a floating menu
  (`DropdownRow`s under `FloatingElement`: "Criar Nova Táctica", "Carregar Táctica", "Copiar
  Táctica"), whose first row is taken by position. With three tactics the picker keeps `Add`
  but hides it, and the tool refuses with "every tactic slot is in use". The picker's other
  dropdown (`tactics-picker-focusser`) is the tactic's own menu ("Definir como Principal…",
  "Gravar", "Carregar…"); it is not the add control.
  The game keeps the wizard on the page it was left on, even across screens (live 2026-12-09,
  #171), so every call first walks it back to the style page with its back button ("<" beside
  "Confirmar"): the enabled `SIButton` inside the wizard (one `ui_find` scoped to it, since the
  tactics screen behind can fill the 200-match limit) that is no page's next button and not in
  an option list. One whose name, or an ancestor's below the wizard, has "back"/"prev" as a word
  wins (never `Background` or `*-no-background`), else the one nearest the next button; each step
  back is confirmed by the previous page's options showing. A label a formation page refuses walks the
  wizard back too (`wizard_rewound` in the error). A formation page opens on its "Sugerido" tab;
  a label missing there is looked for again under "Todos" (the tab's text, by label id).
- `game_tactic_choose` makes one of the three tactic slots the **active tactic** by pressing its
  number in the `tactics-picker`. The active slot sits under `active`: its number under `number`,
  its label the SIText `text` under `text-icon`; every other slot is a button whose SIText holds
  only its number, and inactive slots show no label, so choosing by name presses the slots in turn
  and makes the first one active again when none matches. Live (2026-12-01, Houston): slot 3 held
  "5-2-3 MD Com Extremos Cauteloso - Contra-Ataque Directo" while training ran on slot 1's
  "4-3-3 MD Com Extremos Positivo - Controlo da Posse de Bola", and the Minnesota report named
  the 4-3-3 MD Com Extremos as a shape that troubles them; choosing "posse" moved the header and
  the starting XI (11 filled) to slot 1. The team selection screen
  (`FullScreenTeamSelection`) heads its pitch with the same `tactics-picker`, so there the tool
  presses the slot in place and leaves that screen open (live, 2026-12-02). From a screen with no
  picker it opens the tactics screen from the menu bar's `ClubTacticsButton` and leaves that open.
  Either way the choice is confirmed by the picker's header showing the slot and its label.
- `game_set_pieces_setup` walks `SetPieceWizard`: six steps, each the radio holding the staff
  suggestion, then "Confirmar"; it presses nothing in the editor that follows. The badge reads
  "Sug. da Eq. Técnica" in Portuguese and "Staff Preference" in English, where it sits under
  `StaffPreference` and `SIVisibleStaffPreference`; the tool knows it by that place, or by a text
  starting with "sug" (live 2026-12-04; before, English runs took each step's first option).
  A fresh career may leave set pieces delegated: the set-piece screen then shows
  `SetPieceResponsibilitiesSelection` with the staff member's name under `AssignableStaff` and a
  segmented pair, `TakeControlSetter` ("Assumir Controlo" / "Take Control") and a disabled
  `DelegateSetter` ("Delegate"). Pressing the `SIButton` inside `TakeControlSetter` hands set
  pieces to the manager and opens the wizard at its start page, which has no way out: left
  halfway and reopened, the screen shows the wizard on the same step, and no longer the
  responsibility view. Once the wizard is confirmed, the screen showed no `DelegateSetter` or
  other way to hand set pieces back (live 2026-12-04, both languages). After the confirmation the wizard
  stays on screen for a few seconds with only "Creating Set Piece Routines" and no button, then
  hides and the editor shows.
  `game_set_pieces_setup` tells the three states apart by what each shows (the responsibility
  view, the wizard with a choice or an enabled button, or the editor with a set piece type) and
  waits for one: on the delegated
  view it reports who is responsible. With `apply: true` it
  presses Take Control and walks the wizard, and reads the editor back.
- `game_penalties_manage` and `game_set_piece_takers_manage` add a taker (`action: add`). The
  squad list beside the takers (`LHSPanel`) is a streamed table: each `streamed-table__row` holds
  a `SelectionCell` and the player's name. Pressing the cell selects that row alone; pressing it
  again keeps it selected, so a selection cannot be cleared, and it adds nothing by itself. The
  add buttons stay disabled until a row is selected: one `SIButton` under `Buttons` for
  penalties; `AddToLeftFootTakersButton`, `AddToRightFootTakersButton` and the both-feet button
  under `CanAddToBothEnabled` in `SetPieceTakerPopupCard`. A dry run stops after
  the selection and reports whether the button is enabled. A new taker joins at the bottom, and
  survives leaving and reopening the screen. Takers belong to the set piece type the popup shows,
  and its `SetPieceTypeDropdown` nests types: "Livres" / "Free Kicks" and "Lançamentos" /
  "Throw-Ins" are folders (`ChildDropdown`) whose types open in the menu's next level, which each
  folder reuses. With set pieces delegated, `game_set_pieces_manage`, `game_set_piece_routine`,
  `game_set_piece_takers_manage` and `game_set_piece_priorities` refuse and name the staff
  member; with the wizard left open they refuse and point at `game_set_pieces_setup`. Before,
  `game_set_pieces_manage` read every field as null there and `game_set_piece_routine` failed
  with "shows no instructions" (live, 2026-12-04). Disabled scenario or delivery buttons (such as
  `defending` on throw-ins) return a clean `precondition_failed` refusal (live 2026-12-05, #85).
  `game_set_pieces_manage` chooses the type through the same menu, opened by pressing the
  `SIDropdown` that holds the type's label under `SelectBar`. Pressing it toggles the menu, so a
  menu left open is used as it is; a tooltip is a `FloatingElement` too, so the menu is the one
  holding `ChildDropdown` folders. The popup opens on the screen's type with that type's
  takers, but its own dropdown changes the label without always changing the takers: after two
  removes under Largo, a switch to Cantos showed "Cantos" over Largo's takers, an add went to
  Largo, and closing and reopening the popup gave back the screen's type. Nor does an open popup
  follow the screen: left open on Largo while the screen switched to Cantos, it showed Largo's
  takers under the label Cantos. The label is no evidence of the takers. So every
  `game_set_piece_takers_manage` call closes an open popup, sets or reads the type on the screen,
  reopens the popup and checks the type it shows (live, 2026-12-04; the first failure reproduced
  on master 7656b4f). When `taker-button` is absent, the tool checks the live routine binding
  (`SetPieceScenario`, `SetPieceTaker` via `ui_bindings`) and category headers independently so a
  late-drawn button on an attacking corner or free kick fails as `not_confirmed` instead of a false
  "no takers" refusal, while throw-in types and defending corners/free kicks refuse cleanly naming
  the type and scenario shown (live 2026-12-05, #85). The popup's own menu still lists the throw-in types, so whether the
  game keeps throw-in takers is not known.
- `game_set_piece_routine` reads and optionally switches the active side (`side: "left" | "right"`,
  verified via `SetPieceSide` in `ui_bindings`), and sets a slot's primary or fallback instruction
  from the slot's `FloatingElement` menu. An instruction only one slot may hold ("Esperar ao 1º
  Poste", "Marcar GR") is greyed out in the other slots' menus: its `SIText` is not `enabled`, and
  the tool refuses it with `held_by` (checking both primary and secondary/fallback holders) and
  closes the menu (live 2026-12-05, #85).
  Which player fills each slot comes from the slot's category and the squad's ranking for it
  (below); the screen moves an instruction between categories by dragging. `action: "drag"` (slot
  onto `to_slot`) and `routine` (a click on a routine's numbered toggle, which answers only the
  pointer) do this through `ui_pointer` steps (a synthetic gesture spread over frames), read the
  screen back and refuse when it did not change (proven live in Portuguese and English 2026-12-08).
  The toggles are `SIButton`s under `buttons-hero-toggle-buttons-inactive`; the instruction rows
  are unnamed `FMDraggableObject`s inside each category's own one. A drop moves one slot into the
  target's category and the game gives it an instruction of that category ("Atacar 1º Poste"
  dropped on Criadores became "Chegar Perto"), so the reply counts the slots per category.
  Sent in one frame, the same events left the source row marked `drag-over` and dropped nothing. The starting-eleven preview shows the result: the switch is the `SICheckBox` `inputs-switch-toggle-default` under
  `Container-PreviewButton`, and each player's card holds `PlayerName`, `Number`,
  `ActualPosition` and `SetPieceInstruction` two levels below the card; the taker sits under
  `SetPieceTakerPreviewVisible`. While the preview is on, the routine's rows and the delivery,
  aim and taker fields are hidden, so every set-piece tool that opens the screen turns it off
  first (live 2026-12-04). Throw-ins lay the
  routine out without the A/C/D rows, and their preview shows no `SetPieceInstruction`.
- `game_set_piece_priorities` presses a category header (the `SIText` under `OpenCardButton` in
  `SetPieceInstructions`), which opens `SetPieceInstructionPopupCard`, "Reordenar a sua equipa".
  Its tabs are `SIButton`s under `ButtonGroup-AtkCategories-1`, the shown one carrying
  `buttongroup__button--active`. Each row of the ranking and of the category order is an
  `FMDraggableObject` named `DragObject`; besides dragging, it holds an up and a down `SIButton`
  (under `upenabled` and `downenabled`) that answer a press, and the move applies at once, with
  no confirmation. A player row holds the name (`primary-text`), `fm-tactics-shirt-number`,
  `PositionDetails` ("Titular como MOD", "Suplentes", "Fora da ficha de jogo") and one
  `badge-text` per rating heading after "Escolha" and "Jogador". "Marcador de Cantos" heads the
  category order greyed out (the set piece's taker; "Marcador de Livres" on free kicks). Passing
  `category` without `player` with `action: "move_up" | "move_down"` reorders `category_order`
  (refusing the fixed taker entry cleanly). `action: "drag"` with `player` and `to_player` (or
  `category` and `to_category`) drags a row onto another by `ui_pointer` and reads the lists back
  (proven live in Portuguese and English 2026-12-08; both rows must be bound in one view). The
  ranking is a virtualised list: its `SIScrollView` (the deepest one holding a player name)
  binds only the rows near its offset (13 at the top, 24 halfway down), so the tool scrolls it
  and joins the views by name to read the whole squad (30 players), and scrolls until a player's
  row is bound before pressing its button. A move in the attacking ranking under Cantos showed under Largo too. The footer's
  `SIDropdown_AskSetPieceCoachToAssign` offers "Pedir para atribuir" all categories or one, driven
  via `action: "coach_assign"` (mapped structurally by tab index in any language; live 2026-12-05,
  #85). The tool closes the popup by the button under `close-button` (live, 2026-12-04).
- `game_meeting` reads the `TeamSpeakToDynamicCard` options (`StandardButton` texts grouped by
  `GroupTitle` under `NewsResponseOptionalButtons`), picks one per round, and leaves through
  "Terminar conversa" or `continue-text`. Leaving by `continue-text` ("Sair da reunião") does not
  conclude the meeting: its message still waits, and reopening it resumes the conversation where
  it stopped, so the reply says `concluded: false`. The pre-season expectations meeting runs past
  a dozen rounds on first options (league, cup, promises, code of conduct), and the first options
  make promises ("podemos alcançar o Play-off").
  It also holds a `QuickChatDynamicCard` (asking an agent about a player's availability from
  `game_player_action`, live 2026-12-09): the same answer buttons, ended by "Terminar conversa"
  under `ExitButtonsVisible` inside the card, which concludes the chat (#183). The screen behind
  the card keeps its own shown `continue-text`, which is never taken for the chat's exit.
- `game_match_play` reads the stage from `open_panels` and the flow state, and resumes from it.
  With `apply: true` and the default mode it takes the team selection's instant result:
  "Jogos de Hoje" → "Confirmar Equipa" → `FullScreenTeamSelection` (quick pick when the
  eleven are not filled) → "Resultado
  Instantâneo" (the `label` under `InstantResultEnabled` in `TeamSelectionTitleBar`, beside "Ir
  para o Jogo") → `InstantResultPanel` ("Tem a certeza que pretende deixar a gestão deste jogo ao
  cuidado da sua equipa", its primary button) → `TeamSelectionInfoDialog` ("Continuar com a
  simulação de jogo?", "Sim") → processing for a few seconds → the inbox. No match screen opens.
  The panel gives way to the start dialog, which comes before it in the stage order, so that
  press is confirmed by any other stage rather than a later one. With `mode: "watch"` or
  `until: "team_talk"` it walks the match screens instead: "Ir para o Jogo" → `TeamSelectionInfoDialog` "Sim" → `MatchLoadingScreen` →
  `TeamNewsPanel` → `TeamTalkPanel` ("Ir para o Campo" skips the talk) → `TeamLineupPanel` →
  `OverviewPrototype`, where the `settings` button under `MatchPlaybackControls` opens the
  preferences, `InstantResultEnabled` opens `InstantResultPanel`, and its primary button
  simulates the match. When the game holds on `PostMatchNewsPanel` (flow state
  `PressConference`, live 2026-12-01) it ignores the portal's tab event, so the result comes from
  the panel: the opponent is the text under `TeamBlock` in the `TopBar` of the separate
  `PostMatchNewsPanelTitle` document, and the round's results ("Noutros campos",
  `PostMatchNewsBlock_Fixtures`) list each match as the `ClubLink` text under `HomeTeam`, the
  score under `ResultLink`, and the `ClubLink` text under `AwayTeam`; the club's row is the one
  with the opponent, and its side gives the venue (Houston 4 - 0 Charlotte FC read as a home
  win). The bridge lists at most twelve ancestors, too few for a row to name its block, so the
  rows are searched under the block's path, as the fixtures lists are under theirs (a search
  across the screen hit the 200-match cap before the latest rows). Otherwise the result is read
  from a fixtures list (`FixtureSchedule`): the one on screen, else the portal's "Agenda" (`PortalScreen` opened by tab event), else
  `CompetitionFixturesTool` (whose tab event was ignored from the tactics screen and from the
  portal). The score is the last text under `CellButton` (or, in the portal's large fixtures
  tile `tile_states_fixture_schedule_large`, under `ResultContainer`) that reads as one; the
  opponent the `ClubLink` text before it; the venue the one-letter text between them ("C"/"F"/"N",
  casa, fora, neutro). The list prints the home side first (a 1-3 home loss to St. Louis read
  "1 - 3"), so the tool turns it into `goals_for`, `goals_against` and `outcome` at home and
  away. At a neutral venue the nominal home side is unknown (a 1-0 win over Chicago Fire read
  "0 - 1") and those stay null: the match screen's scorebar names the sides only by code
  (`ClubHomeTeamText` "LEO", `ClubAwayTeamText` "HOU"), too loose to match against the list's
  club name. A row read while the list is still binding has its score before its club and
  venue; the tool waits for all three.
  - `until: "team_talk"` stops on `TeamTalkPanel` and reads its groups (`SIButton`s under
    `GroupsVisible`: "Plantel", "Defesas", …, with their enabled state) and each player's
    reaction (`PreMatchTable` rows). Giving the talk is not composed: on a friendly only "Plantel"
    was enabled, and pressing it showed no statements or tones to the bridge.
  - `mode: "watch"` stops on the match screen with the clock and score; the match runs on live
    (00:01 → 06:31 between two reads), and a call without `watch` takes the instant result for
    the rest.
  - The start dialog warns instead of asking when the lineup cannot play ("… está lesionado e
    assim indisponível para este jogo.", a lone `button-secondary-label` "Ok", the text in
    `dialog-description`): the tool acknowledges it, runs the quick pick, and goes on.
  - A continue press that lands while a match panel is still settling is dropped; the tool
    presses again, up to three times.
  - Between two match screens the game has no continue module and no match panel for a moment;
    that read is a transition, never the end of the match.

Live (2026-12-01), isolated session, MCP calls only: on the New England career
`game_match_play` played Toronto FC (1 - 4, through the injured-player warning), Portland (1 - 0)
and FC Dallas (1 - 0) from the fixtures screen; `game_advance` cleared trade offers, match reports
and press questions between them and stopped on match day. A new career (Tiago Ramos → Houston,
random profile, world ready in under a minute) went from its first day to its first match with
`game_advance` → blocker "Introdução às tácticas" → `game_inbox_open_action` ("Começar
Introdução") → `game_tactic_create` (Controlo da Posse de Bola, the suggested formations) →
`game_advance` → blocker "Tutorial de Bolas Paradas" → `game_inbox_open_action` →
`game_set_pieces_setup` (six staff suggestions) → `game_advance` → `game_match_play` (Alianza
Atlético 2 - 2). During that match `game_state` reported `in_match` with `MatchLoadingScreen`,
`TeamTalkPanel`, `TeamLineupPanel` and `OverviewPrototype`, and once `main_menu` in the moment
between the line-ups and the match, when no panel is open. Later the same day: the pre-season
"Reunião sobre expectativas e promessas" blocker went through `game_inbox_open_action` and
`game_meeting` (first left by its exit after the old 12-round cap and resumed, then concluded with
"Terminar conversa"); `game_match_play` read Chicago Fire (neutral, 0 - 1, a win) and St. Louis
CITY (home, 1 - 3, a loss, matching the news); `game_tactic_create` took "4-2-3-1 MD com
Extremos" by name in the open wizard, then created a third tactic (Contra-Ataque Directo, 3-4-3)
through the tactic picker's `Add` menu, after which `Add` was hidden. CF Montréal (home, 0 - 2,
a loss) was played through `until: "team_talk"`, `mode: "watch"` and the instant result for
the rest; Leones F.C. and CT United (away, 1 - 3 and 1 - 5, both wins) matched the news. Not
composed: giving a team talk, orienting a neutral venue's score. Then the instant result from
the team selection: Austin FC by the primitives, and St. Louis CITY (home, 2 - 0, a win) by
`game_match_play` in instant-result mode in under seven seconds, with no match screen opening. Two inbox
blockers on the way were cleared by the primitives, not composed: "Numeração do plantel … a
decidir" (`SquadNumbersTool`: "Pedir a adjunto para atribuir", "Confirmar Numeração do
Plantel", then "Sim" in `GenericModalDialog`) and "Houston envia lista" (`SquadRegistrationCard`:
the button under `CanAskAssistant`, the one under `CanConfirm`, then the modal's primary
button). For both, `game_advance` stops on a `needs_navigation` "Responder" option.

### Transfers and staff hiring

The Rust recruitment flows compose these screens on bridge primitives:
`game_recruitment_read` (the tiles and every scout report row, scrolling the virtualised table),
`game_player_read` (a player report by name, found on screen, in the scout reports, through the
player database or, for the club's own players, on the squad screen), `game_transfer_offer` (a fee,
the director of football's suggestion, or a loan; on a transfer, additional fees and transfer
clauses, on a loan its loan terms, clauses and options, in `recruitment/offer_terms.rs`;
`apply: false` reads the card and leaves by `BackButton`, after undoing every edit with the card's
Undo, the switch between transfer and loan included, because the card keeps its edit session and
its offer type between visits), `game_contract_negotiate` (read, set the wage, sign or cancel the open negotiation),
`game_transfer_status` (an own player's transfer list, loan list and asking price, in
`recruitment/selling.rs`), `game_trade_offer` (read, accept, reject or counter an incoming offer for an
own player, or shop an own player to the other MLS clubs from his open trade request, in
`recruitment/trade.rs`), `game_loan_recall` (recall an own player from his loan, in
`player_actions.rs`), `game_player_offer_to_clubs` (offer an own player to other clubs, for a
transfer or a loan, with optional `list_player` and `explore_offers` checkboxes, in
`recruitment/offer_to_clubs.rs`), `game_clause_activate` (trigger a
contract extension clause or make a buy-back offer, in `player_actions.rs`) and
`game_transfer_offer_withdraw` (in `player_actions.rs`).
`game_transfer_offer_withdraw` (in `player_actions.rs`) withdraws an offer that is out through the
player's actions menu: Transferência -> "Cancelar Proposta de Transferência", an entry the folder
lists only while an offer is out, in place of the top-level "Fazer Proposta". The game asks before
withdrawing (`GenericModalDialog`), and the tool reads the menu back until the entry is gone. The
activity tab's `withdraw-button` withdraws a selected row with no question asked; the tool does not
use it.
`game_loan_recall` (in `player_actions.rs`) ends the loan of a player out on loan through the same
folder: "Retornar do Empréstimo" / "Recall From Loan". The folder lists it for a player out on
loan (Richard Ríos's entry was listed but disabled), enabled only when his loan allows a recall (of Benfica's loans out, only Mohamed Lecat's
loan to Marítimo did, live 2026-12-04). The game asks first ("Fazer Retornar Lecat?" / "Recall Lecat?"), and when the
question is answered it opens a notice in the same `GenericModalDialog` ("Anulação de empréstimo:
Mohamed Lecat irá regressar em breve ao seu clube" / "Loan Recall: … will return to his club
shortly"). The dialog panel therefore never reads as closed between the two, and the tool
acknowledges the notice with its primary button. Right after the recall, the entry is listed
disabled. After the next day the player is back:
his squad folder offers "Available For Under 23s…", the entry is gone, and the inbox holds "Lecat
termina período de empréstimo" ("… foi chamado de volta da sua cedência por empréstimo ao
Marítimo"). A save written then lists him among the youth with `on_loan: false`, and 14 players
out on loan instead of 15. The save's `game_date` did not move.
`game_player_offer_to_clubs` (in `recruitment/offer_to_clubs.rs`) offers an own player to other
clubs through the same folder: "Oferecer via TransferRoom" / "Offer via TransferRoom" opens a
`TransferOfferTool` card with no costs on it. The card holds the director of football's question
("Quer oferecer X a outros clubes?"), the actions "Oferecer jogador" / "Offer Player" and "Discutir
criação de interesse no mercado", a transfer and a loan button, and `propose-clubs-button`
("Objectivos (N)" / "Targets (N)"). That button opens `TransferOfferTargetsBlock`: a
`SelectionField` ("Escolhe um clube") whose menu lists four categories ("Clubes interessados",
"Apresentar oportunidades", "Clubes Parceiros", "Clubes humanos" / "Interested Clubs", "Pitch
Opportunities", "Affiliates", "Human Clubs"; an empty one is disabled). Each category's
`ChildDropdown` opens its clubs, and a chosen club leaves that list. The block also shows the
chosen clubs, "N alvos seleccionados" / "N Targets selected", some checkboxes, Cancel and Confirm.
Switching between transfer and loan drops the targets, so the tool sets the kind first. Optional
`list_player` and `explore_offers` boolean flags toggle the card's transfer/loan-list and
explore-offers checkboxes (undone on `apply: false` dry-run; implemented and mock-bridge tested,
pending live FM 27 proof). The card
keeps its edits and its Undo between visits, so the tool undoes any leftover edit on opening and
reports it as `earlier_edits_undone`. Undo also takes back the targets, the kind and the
checkboxes. "Oferecer jogador" sends at once and closes the card, even with no target. With one
target, the director's note names the club ("será enviada para Pyramids" / "will be sent to
Pyramids"); with several, it speaks of "os clubes que foram escolhidos como alvo". A loan card ticks
its loan list checkbox by default, so sending a loan also lists the player for loan, and he stays
listed after the clubs decline. Live on 2026-12-04, Kamiński's loan status read "Available for
loan" / "Disponível para empréstimo" right after the send in five runs (its tile not yet "Listed"), and
in one (the first Portuguese run) only after the next day. The cause is not established. There is no withdrawal. The entry is gone from the folder until the clubs
answer in the inbox, within five days ("Pyramids rejeita apresentar proposta por Heorhii Sudakov" /
"Pyramids decline to make offer for Heorhii Sudakov"; for several clubs one message, "Clubes
recusam apresentar uma proposta por Jakub Kamiński" / "Clubs decline to make an offer for Jakub
Kamiński"), and then it is back.
`game_clause_activate` (in `player_actions.rs`) uses a clause the club holds, from the player's
actions menu. A contract extension clause is in the contract folder: "Activar Cláusula de
Prolongamento do Contrato" / "Trigger Contract Extension Clause". The game asks first ("Activar
cláusula de prolongamento do contrato por 1 ano(s) para Prince Cissé?" / "Trigger 1 year contract
extension clause for Prince Cissé?"), and once it is answered yes the entry is gone. A save written
then shows his `contract_end` a year later (2030-06-30 to 2031-06-30, live 2026-12-04 in Portuguese
and English). The menu offers no undo. A buy-back clause is in the transfer folder: "Fazer Proposta
de Recompra" / "Make Buy Back Offer". The folder listed it when the report was opened from the
transfer clauses card (`RecruitmentClausesCard`), and often not when opened elsewhere, so the tool
opens that card first. The question names the price ("Tem a certeza que quer recomprar André Gomes
ao Casa Pia por 2,5M €?" / "Are you sure you want to buy André Gomes back from Casa Pia for
€2.5M?"). Once answered yes, the offer is out: the entry is gone, the folder offers "Cancelar
Proposta de Transferência", and `game_transfer_activity_read` lists it as "Proposta feita" / "Offer
Made" at the price. Casa Pia accepted within days ("André Gomes certo no Benfica" / "André Gomes
set to sign for Benfica"). After `game_transfer_offer_withdraw`, the buy-back is offered again.
With `apply: false`, the tool reads the question, answers no and checks the entry is still listed. A
question that does not name the player is answered no and reported as an error (a guard, not seen
live). The report is opened by the player's link on the clauses card; a player out of its view is
opened elsewhere, where the entry was often missing (#81). Release clauses and options to buy were
not seen in a menu, and the entries match only their Portuguese or English label.
`game_advice_apply` reports an action that opens a screen ("Abordar Para Assinar" opens the
contract negotiation) as `opened`. Live (2026-12-09) the inbox tore the advice card down before
`ContractNegotiationTool` listed in `open_panels`; a stale path while waiting counts as "not yet"
(#191). They were verified live (2026-12-01, Houston career): an offer
on the director's terms was sent, a fee was set and read back, and a staff contract was signed.

The answers arrive in the inbox from the director of football over the next days, and the player's
personal terms are agreed without a negotiation card. "<Name> certo no Houston" ("X chegou a acordo
para juntar-se ao clube") asks for "Aceitar"; after it comes "<Name> assina pelo Houston". A staff
hire has the same "certo no" message, then "concretiza transferência". "Transferência de X … adiada?"
asks whether to postpone a transfer that cannot complete now: "Não" cancels it. Live, an offer over
the transfer budget with the Designated Player slots full was cancelled that way, so read the body
before answering.

A player missing from the scout reports is found through the player database, the recruitment
screen's "Base de dados de Jogadores" tab (`PlayerSearchReport`). It has no name box. Instead, its
"Editar Pesquisa" button opens `PlayerSearchConditionFiltersCard`, where "Adicionar Condição" adds a
"Nome" condition with a `TextField`. "Aplicar" filters the table. The full name is tried first,
then the last name, because the game may hold a longer name than the save's ("Daniel Aguirre").
The table binds only the rows in view, so it is scrolled. The database lists only players the
club's scouting knows. Live, LAFC's Hugo Lloris was found this way, but Guadalajara's Daniel
Aguirre was not listed at all. The condition stays on the card, and the next search reuses it.

Two things the tools rely on and the screens do not name. The menu entries and the transfer tab are
matched by the game's Portuguese labels. On both speak-to cards the actions and the exit share
`NewsResponseOptionalButtons`; the actions carry a `TitleFrame` and the exit ("Sair", shown once
the card has answered) does not.

Two primitives were added for them:

- **Following a link.** A person's or club's name in a list is an `SIText` whose text holds a
  `<link="0">` tag. Pressing the text, or the `NavigableLink` around it, does nothing. Instead,
  `game_ui_press` with `link: 0` calls the text's own `SIText.InvokeLink`, as a click on the name
  does. From a scout report row it opens `PlayerReport`.
- **A number inside a combobox.** A transfer fee is an `FMCombobox`. It is made of a display button
  showing "155m €", a hidden `SILongField` and −/+ buttons. Setting the field alone changes nothing
  on screen. `game_ui_set_value` on the `SILongField` sets the value and then runs the combobox's
  `OnLostFocusInput`, the step that leaving the typed field takes. That step sends the validation
  value and hides the input, and the reply's `field` is `FMCombobox`. Live, 155m € became 165m €
  in the value and in both budget costs.

The screens, in order:

1. **Recruitment.** Open it with `game_open_panel` `RecruitmentScreen`. It shows the transfer and
   wage budget, the window's remaining days, the scout report rows
   (`player-name-button-template`, age, nation, `ClubLink`, position, value range, grade and
   recommendation), the staff role tiles and the incoming offers count.
2. **`PlayerReport`.** Reached through the player's link. Document `0/6/0` holds the attributes
   (label plus `badge-text`), positions, roles, personality, traits and stats. The title bar's
   secondary tabs include "Transferência", which is an `SIDropdown`. Pressing it calls
   `ShowDropdown`, and the menu's `ActionEntry` rows appear under `0/19`. The rows change with the
   player: "Fazer proposta de negócio" and the loan or exchange entries for a player with a club,
   and "Fazer Proposta" with "Perguntar a agente sobre disponibilidade" for others. Pressing a row
   goes through `NavigationSubmitEvent`.
3. **`TransferOfferTool`.** The director of football's advice comes first, with the opening offer,
   the ceiling and suggested clauses. The actions are "Apresentar Proposta", "Sugerir Termos" and
   "Usar sugestão de …". After them come the offer type (transfer or loan), "Negociável" and "Sem
   data-limite". The fee is the combobox above. Then come the transfer date, add-ons and clauses
   ("Adicionar"), Undo and Reverter, the budget costs (`Text_TransferCostValue`,
   `Text_TotalCostValue`) and the budgets still available. The player panel and the director's key
   considerations close the screen; for the MLS these include roster rules. The title bar's
   `BackButton` leaves without sending.
   "Proposta de empréstimo" turns the card into a loan offer (seen 2026-12-04 on Salis Abdul
   Samed): its rows sit under `loan-offer-scroll`, built like the transfer's
   (`frames-contract-terms`). The loan's own rows come first: two monthly fees (an `SILongField`;
   20 000 € shows as "20m €"), two wage shares whose dropdown lists "Não Especificado", "0% (N/D)"
   and each tenth with its weekly amount ("20% (2 000 € p/s)"), and the duration (months up to 12,
   or "Final da Época"). "Cláusulas de Empréstimo" (`loan-clauses-template`) holds the agreed
   playing time and the preferred positions and roles with and without the ball; a role row is
   disabled until its position is chosen. Its add menu (`Frame_AddDropdown`) offers an option to
   buy, which adds sections of its own ("Taxas de empréstimo-para-comprar", future fees and
   clauses), a buy-back price (greyed out here) and competition and award bonuses, which open a
   submenu. "Opções de empréstimo" (`loan-options-template`) holds yes-or-no rows with a remove
   button; its add menu greys out the options on the card and those the deal does not allow, and
   a removed option comes back enabled. `loan_options` naming an option already on the card presses
   nothing and reads that row back with `added: false`. "Pode ser chamado de volta" carries an expiry date
   selector ("Sem Prazo de Expiração"). Undo takes back each edit one press at a time, the press on
   the loan button too, after which the card is a transfer offer again with Undo disabled.
   `game_transfer_activity_read` lists the sent loan as "Empréstimo", "7 meses", "Pode ser chamado
   de volta", with a monthly amount of 28,5m € for a 20m € fee and a 2 000 € p/s wage share. A card
   left as a loan offer opens as one the next time, without the transfer costs; "Proposta de
   transferência" turns it back. After a loan offer was withdrawn the card opened as that loan,
   locked: every loan row disabled, both add menus empty and the transfer button disabled. Once,
   the competition bonus showed greyed out after the duration was changed; why was not established.
4. **`ContractNegotiationTool`, for staff.** A staff advice card's "Abordar Para Assinar"
   (`SuggestionActionButtonLabel` in `PortalMessagesTool`) opens it. It shows the person and job,
   "Finalizar Acordo" and "Cancelar negociações", the role and secondary role, the contract type,
   the wage combobox ("2 900 € p/s"), the start date and duration, bonuses and clauses, and the
   staff counts per department (for example "Preparadores 11/15"). "Cancelar negociações" asks for
   confirmation in `GenericModalDialog`, and the primary button ("Confirmar") closes the screen.
5. **`ContractNegotiationTool`, for a player's renewal.** The report's "Contrato" menu holds
   "Iniciar negociações contratuais"; its `GenericModalDialog` recommends talking to the agent
   first, and "Sim" opens the card. "Discutir novo contrato com agente" opens
   `QuickChatDynamicCard` instead, whose reply options do not show in the tree `ui_find` walks. The
   agent negotiates in stages: "Finalizar Promessas" agrees the promises (playing time, start
   date) and the card answers with the contract terms and "Finalizar Acordo";
   `game_contract_negotiate` sign reports that as `stage_agreed` with `next_terms`. Cancelled
   talks take the start entry out of the menu for a while. A minimum-wage contract ("Salário Mínimo
   Sénior") keeps its wage whatever is set. Verified live (2026-12-01): Logan Erb's renewal went
   through both stages to "Finalizar Acordo", and the agent answers in the inbox. On a "Sénior"
   contract the wage is set (Lawrence Ennali, 11 000 € asked down from 12 250 €): the first action
   becomes "Sugerir Termos", and sign puts the terms to the agent, who agreed them and offered
   "Finalizar Acordo". `game_contract_negotiate` reports that answer as `proposed` (the card stays on
   the same stage), not as a stage agreed. The answer can be the agent's own terms: offered 7 000 €
   against 8 000 € asked, João Fonseca's agent came back at 7 750 € with the removed bonuses
   restored, and "Finalizar Acordo" then agrees what the card shows. The game greyed "Sugerir Termos"
   out when the wage was far below the ask (3 000 € against João Fonseca's 8 000 €, 10 000 € against
   Dodi Lukébakio's 48 000 €, the wage being the only change in the second), yet took 10 000 €
   from Dodi with other terms changed and 2 000 € against Miguel Figueiredo's 7 250 € on its own.
   The agent then answered that the offer was too far off and the talks would end without an
   acceptable one, and put its terms on the card (Figueiredo's at 6 750 €); why the action greys
   out was not established. On a
   greyed-out action sign answers `precondition_failed` and sends nothing, and the wage and edits
   stay on the card. Changed promises turn "Finalizar Promessas" into "Sugerir Promessas" the
   same way: the agent answers and the card stays on the promises stage.

   The terms are rows. A row is a `primary-text` label under a section whose name ends in `-term`
   (the main terms) or under `add-on-list` (bonuses and clauses) or `future-playing-times-list`
   (playing-time promises), together with the nearest `buttons-controls-pc-default`, its delete
   button: the row is the deepest element both sit under. An amount is a hidden `SILongField`
   drawn by an SIText with class `si-combobox__preview-element`; a choice is a shown `SIDropdown`
   (`inputs-combobox-default-default`) whose SIText `text` is the value; some rows (Cláusula
   Rescisão Por Lesão, a captaincy promise) hold no value, and a release clause adds an expiry date
   ("Sem Prazo de Expiração"). The main terms have no delete button. Delete removes a row at once,
   with no question, and the card has no Undo. "Adicionar bónus" (`add-bonus-dropdown`) and
   "Adicionar cláusula" (`add-clause-dropdown`) list every type, disabled when it is on the card or
   excluded by another term; at the promises stage the first lists promises and the second is
   absent. Some types (Bónus Competição, Bónus de Prémios, Prémio de Golo após atingir Marca na
   Época, Bónus de Época Por Assistências, Cláusula de Igualdade) open a further choice in the menu and add nothing on their own.
   Each hover opens its panel as a further level of the menu (`0/19/1`, `0/19/2`, …), and on
   2026-12-09 (Arsenal, Portuguese) the panels of earlier hovers stayed in the menu, so a type's
   choices are the entries of the level its own hover opened. In "Bónus Competição",
   "UEFA Champions League" carries its own `ChildDropdown` and opens a third level, the stage. A
   row just added shows for a moment without its label, while the list binds.
   On a renewal of 2026-12-08 (Agustín Bouzat, Portuguese), hovering the row's `ChildDropdown`
   (`bridge::ui_hover`) opened a second panel (`0/19/1/…`) and pressing one of its entries added the
   row, labelled by that choice ("Prémio após conquistar Fair Play Individual - MLS (Exclui Época
   Actual)"). `game_contract_negotiate` drives it with `choice` on a bonus or clause, proven through the
   tool in Portuguese and English the same day (see `docs/progress.md`).
   Leaving the card by another screen keeps the negotiation and its edits, and reopening the
   renewal resumes it; after a cancel the menu holds only "Contrato", "Dispensar" and "Rescisão
   Amigável". The game rounds some amounts it is given (a loyalty bonus of 580 000 € shows
   575m €). Verified live in Portuguese and English (2026-12-04) on Dodi Lukébakio and Miguel
   Figueiredo, and in Portuguese on João Fonseca; the cards of João Rego (transfer listed) and Josh Wynder
   offered only "Sair".
6. **`TransferStatus`, an own player's transfer status.** The report's "Transferência" menu holds,
   besides its `ActionEntry` rows, the `NavEntry` "Situação de transferência", which opens this
   page in document `0/6/0`. The left frame's tiles show the transfer value, the transfer and loan
   status ("Listado", "Indefinido") and the interested clubs ("Propostas (n)", "Interesse activo",
   "Interesse falado"). The bottom frame has a transfer tab and a loan tab: `SetTransferStatusDropdown`
   ("Sem estatuto definido", "Na lista de transferências") with the asking price, and
   `SetLoanStatusDropdown` ("Sem estatuto definido", "Disponível para empréstimo", "Indisponível
   para empréstimo"); the tab behind keeps its dropdown's text empty. Their options are menu rows
   under `0/19`, and choosing the one shown closes the menu without a change. The asking price is an
   `FMCombobox` that refuses a typed amount; its display button opens presets (the estimated value,
   then steps from 10m € to 349M €) and −/+ step it. Nothing is kept until `ConfirmButton`.
   Verified live (2026-12-01): Agustín Resch was listed at 500m €, read back from another screen,
   and unlisted.
7. **`TradeOfferTool`, an incoming offer for an own player.** The inbox message ("Inter Miami propõe
   troca com o Houston") has the actions "Ver Prop.", "Rejeitar" and "Aceitar"; "Ver Prop." opens
   this card in document `0/6/0`. The Director of Football speaks in its bubbles (the General
   Allocation Money left and, after "Pedir opinião do Director desportivo", a verdict), and its
   actions are "Aceitar Proposta", "Pedir opinião do Director desportivo" and "Rejeitar Proposta"
   (`TitleFrame` under `StandardButton`). The items sit in two sections, `items-to-be-received-text`
   then `items-offered-text`: each the club's name, then rows of a kind (`primary-text`: "Nome",
   "Alocação do Draft", "Atribuição Geral de Fundos") and its value (a `SelectionField` text or an
   unnamed amount). Between them, `assistant-recommendation-label` and `entire-offer-text` hold the
   recommendation and the whole-offer controls. "Rejeitar Proposta" redraws the card without its
   actions, then closes it; the message is then answered and keeps no action. Verified live
   (2026-12-01): Inter Miami's offer of two 2027 first-round picks for Felipe Andrade and 97m € of
   General Allocation Money was read, the director advised accepting, and it was rejected. Over
   the following weeks five more trades (NYCFC, Inter Miami twice, and CF Montréal twice with
   the money on the received side) were read and rejected, each reporting `closed: true` and
   leaving the message answered.

   A plain cash offer ("Stoke faz oferta de 500m € por Ennali") opens `TransferOfferTool`
   instead, the card our own transfer offers use, so `game_trade_offer` waits for either card. It
   counts that card as an incoming offer only if its actions answer an offer ("Aceitar
   Proposta", "Rejeitar Proposta"; ours are "Apresentar Proposta", …), and reads it with
   `parse_offer`: `kind: "transfer"`, the club, the player, the terms (fee, instalments, add-ons,
   sell-on percentage), the fee and total, the director's bubbles as `advice` and the
   `comments-list` notes (the decision deadline, the MLS sell-on share, solidarity). The card is
   recognised by its actions before it binds the offering club (`club-player-text`): Inter's
   offer for Mosquera read `club: null` straight after "Ver Prop." (live 2026-12-09), so the
   tool reads a cash offer up to six more times until a club shows (#199). It also
   offers "Adiar Proposta" and "Discutir criação de interesse no mercado". It has no "Pedir
   opinião", so `advice` is a trade-only action. Accept and reject close the card at once, with no
   confirmation. A summary message ("Houston: Chegam propostas por Ennali") holds only "Aceitar/Rejeitar todas as
   propostas restantes" and is refused as no offer to view. Verified live (2026-12-01, the
   "ofertas" test save): Stoke's offer for Ennali and Miami FC's for Miller were accepted. QPR's
   and Millwall's for Ennali, FC Twente's for Herrera and UCV's for Correa were rejected. Each
   reported `closed: true` and left the message answered. Both accepted sales were then
   cancelled, and not by the game. The sale's agreement message ("Ennali certo no Stoke") offers
   "Cancelar" as its first silent option, and `game_advance` answered it that way. Its log
   showed `{"action": "answer", "option": "Cancelar", "title": "Ennali certo no Stoke"}` on a
   replay from the same fork. A completed sale has not been seen yet.

   A loan offer ("Santa Clara tenta empréstimo de Afonso Ferreirinha") opens the same card with
   our loan card's rows (`loan-offer-scroll`, `loan-clauses-template`, `loan-options-template`),
   plus, for a loan with an option to buy, sections titled `ltb-fees-title`,
   `ltb-additional-fees-title` and `ltb-clauses-title` ("Valor opcional futuro", "Por jogo na
   liga", "Número mínimo de golos na liga"). They sit in `loan-offer-scroll` outside the
   templates, so they are read and set as `loan_terms`. The rows are enabled, the role rows once
   a position is chosen. Its actions are "Aceitar Proposta", "Usar sugestão de Mário Branco" and
   "Rejeitar Proposta" (in English also "Persuade to Join Santa Clara" and "Discuss Generating
   Market Interest"). One edit, the suggestion included, swaps them for "Negociar Proposta",
   "Sugerir Termos" and the suggestion (in English "Reject Offer" stays), and enables Undo; one
   Undo per edit brings the original actions back, and "Reverter" undoes all at once and keeps
   the card open. Of the two `undo-enabled` elements the first is hidden. The suggestion's label
   holds the director's name, and the action goes once its terms are on the card.

   **Counteroffer.** `game_trade_offer` with `action: counter` takes the kind from the card (it
   never presses the loan or transfer buttons), checks every request against the card before
   the first edit, shapes the terms with the loan offer's code (`offer_terms`), and presses only
   by label: on this card a position can be accept or reject. Before sending it requires the
   terms to differ from the offer's and "Negociar Proposta" to show. "Negociar Proposta" closes
   the card with no dialog; the message's body becomes "O Benfica decidiu negociar a proposta por
   Afonso Ferreirinha." and it reads `responded`, and the activity lists the offer as "Negociada"
   ("Empréstimo com opção de compra", "4,1m € (5,5m €) p/m"). With `index` while the offer's card
   is already open, the inbox cannot be reached behind it ("no secondary tab reads …"), so the
   open card is used when the message names its club and player and is unanswered. A few days
   later the club replied with a new message ("Ver Prop.", "Rejeitar", "Aceitar"). Its card
   holds the club's new terms and shows "Negociar Proposta", "Sugerir Termos" and the suggestion
   before any edit, with no accept or reject in Portuguese and only "Reject Offer" in English;
   its message offers "Aceitar" / "Accept" (not run). Its director's bubbles still cite the first offer's cost.
   Verified live (2026-12-04, Portuguese and English, the same build): previews, the suggestion,
   an error mid-way and same-value edits were undone, and one counteroffer was sent per language.
   A cash offer's counter (`fee` read back by its amount, `fees`, `clauses`) has not run live,
   and whether our own offer card can show "Negociar Proposta" is unknown.

A dropdown tab's menu stays open when pressed again: `SIDropdown.ShowDropdown` does not toggle. The
title bar's `BackButton` closes it, and leaves the report too.

### Live staff directory, search and display language

`game_staff_read` opens Club → All Staff; `game_staff_search` opens Recruitment → Staff Search.
These return the names and cells FM actually renders, not its backing records or full-truth save
tables. They work with fog on. `query` filters this viewport (e.g. a job label); for a wider name
search use `game_staff_search {"name":"Costa"}` to apply the game's own name filter. The game
keeps the filter. To browse, pass `scroll_offset: 0` for the top, then larger offsets in FM's
scroll units up to `scroll_max`. No visible name cells does **not** mean the database is empty.

`game_preferences_set {"language":"English","apply":false}` previews without touching the
game. Apply uses a fresh Preferences → Region → Language setting, selects the exact displayed
option, confirms once and reopens Preferences to verify it. An already-open Preferences card is
refused so somebody else's pending changes aren't saved. If the returned `preferences_left_open`
is true, dismiss the inspection card before starting a new change. The supported setting is
display language, not database language, currency or autosave. A missing read-back is not success.
The menu fallback is verified by PT/EN fixtures only; this flow has not been tested in a live game.

### Training calendar and delegated training

The training calendar sits in the Training screen's "Overview" subtab. Its grid is five or six
Monday-first weeks. The month label gives only the year, so `game_training_schedule_set` with a
`date` tells the month by the weekday of the 1st, the month's length and the previous month's
length. A twin month (Jan/Oct 2029) is accepted only after counted Prev/Next steps. Pressing a
slot opens `TrainingSessionSelectCard` about 0.5 s later. A closed card stays in the tree.

When general training is delegated, the slot press asks nothing. The question comes at the
card's Confirm, about 4 s later, as a `GenericModalDialog`: "Do you want to take control of
general training?". Its buttons are "Yes, but only this once" (`si-visible-primary`), "Yes, and
take control of all general training" (`si-visible-secondary`) and Cancel (`si-visible-tertiary`).
A press made while the dialog still binds is lost, so the tool presses again until it closes.
Without `take_control` the tool presses Cancel and refuses; `once` and `all` answer the question.
After `all` the question no longer comes. Verified live in English (2026-12-04): refusal,
`once`, `all` and a set with no question. Handing training back to the staff was not tried.

### Additional management tools (mock-bridge tested, pending live FM 27 proof)

The following tools and extensions are implemented and unit-tested over scripted mock bridges, and
await live FM 27 verification in the isolated session:

- `game_scouting_focus_manage` `action: "delete"` — permanently deletes a recruitment focus across
  all scouts on `RecruitmentScoutAssignmentsCard` via `EventFmxRecruitmentFocusRemove` + modal
  confirmation + read-back (`apply: false` previews).
- `game_friendly_cancel` — cancels a scheduled friendly on `CalendarToolFixturesTab` via
  `EventFmxCancelFriendly` + modal confirmation + read-back, refusing competitive fixtures (to
  change a friendly, cancel it and call `game_friendly_arrange`).
- `game_internationals_read` / `game_internationals_manage` — `SquadInternationalsTool` is a
  virtualised list of competition tables (one per international fixture; FM27 keeps about three
  alive and recycles them as it scrolls), so the read walks the list's `SIScrollView` and reads
  cells by column index (the average rating draws no text). Instructions are set on that screen,
  not on `PlayerReport`: select the row (`ExpandedToggle`), press the `DropdownMode` actions
  dropdown, hover the entry's `ChildDropdown` in the `FloatingElement` menu, press an option; no
  dialog follows and the cell shows a short form ("45 mins"). An `N/D` call-up hides the dropdown
  and is refused with `precondition_failed`; dry-run preview by default.
- `game_discipline_manage` — `mode: "code_of_conduct"` adjusts fines on `DisciplineTool ->
  CodeOfConductTab` (`EventFmxCodeOfConductIncrementFine`, `DecrementFine`, `ChangeFine`);
  `mode: "sanction"` runs player discipline and warning actions (`PersonDisciplinePlayer`,
  `WarnPlayerConduct`, `WarnPlayerPerformance`, `WarnPlayerTrainingDevelopment`).
- `game_training_schedule_manage` — manages full weekly training schedules (`read`,
  `select_schedule`, `copy_week`, `paste_week`, `reset_week`, `clear_week`, `create_custom`,
  `delete_custom`) via `EventFmx*` bindings and schedule dropdowns on `TrainingOverviewCalendar`.
- `game_mentoring_group_set` — now scrolls the virtualised player table (`scan_list` +
  `bind_mentoring_row`) instead of stopping at the ~16 visible rows.

### Labels in any language

The game flows press what the game shows, so they must find a label in whatever language the
client runs (ADR 0013). A flow names a label by its Portuguese literal, and English where it has
one. `crates/fm-mcp/src/game/labels.rs` turns those literals into what the client shows now:

- `label_ids.rs`, generated by `tools/lang/label_ids.py`, maps each literal to its **label ids**,
  the string-table ids the game draws it from;
- the bridge's `translations` op reads those ids in the current language once a minute;
- `matches_any`, `nav_entry`, `shown_labelled`, `is_label` and `contains_label` accept the literal
  or any of those texts.

A literal without a safe id matches by its own text. `tools/lang/README.md` says how to capture
the ids for a new label.

The job market's `Filtrar` popover has no label ids and no names on its entries, so
`game_job_market_read` finds a job type box by its section and place in `filterobjectlist`
(section 0, boxes 1 to 3 for club, international and international youth jobs), and leaves box 0
(`Emprego`) as the player set it. Section and place are read against the list's own
`unity-content-container`s, so a section scrolled off does not shift the others; the list is
looked for in every shown `FloatingElement`, since a tooltip is one too. Boxes are ticked before
others are cleared, and a failed step puts them back and closes the popover.

Confirmation dialogs are answered by their structure, not their words: `career::dialog_button`
presses the button under `si-visible-primary` to confirm and `si-visible-secondary` to decline.

Money is parsed in both formats the game uses: "23,5m € p/s" in Portuguese (`m` is thousands)
and "€23.5K p/w" in English (`recruitment::parse_money`).

Text the game builds from data has no id, and is still matched by its Portuguese or English
words (with `ui_bindings` resolving subtab `ActionID`s, `ActionResponseValue` FourCCs and
`EventToPluginContext` `event_id`/`event_name` first — closing #93 and #96):

- role and mentality names (`roles.rs`, `tactics.rs`), which are read and reported as shown;
- the action tiles' names on the recruitment screen. The club screen's tiles are found by the USS
  class on their icon instead (`game-concepts-transfer_large` for "Orçamento para
  Transferências/Salários", "Transfer/Wage Budget" in English);
- staff Contract menu entries (`PersonApproachToSign`, `PersonOfferContract`,
  `PersonMutualTerminationContract`, `PersonReleaseClubFreeTransfer`) and player action entries
  (`game_player_release`, `game_transfer_offer_withdraw`, `game_loan_recall`,
  `game_clause_activate`, `game_player_offer_to_clubs`, `game_contract_negotiate`,
  `game_discipline_manage`) now resolve via `ui::subtab_action_label`
  (`FMSubtabActionEntry` `ActionID` through `ui_bindings(subtabs: true)`), keeping PT/EN text only
  as fallback for older bridges;
- incoming offer actions (`recruitment/trade.rs`) and `game_player_offer_to_clubs` send
  (`recruitment/offer_to_clubs.rs`) now resolve via their bound `ActionResponseValue` FourCC
  through `ui_bindings` (closing #96), with PT/EN text kept only as fallback;
- event-driven action buttons (such as focus removal, friendly cancellation, fine adjustments and
  training schedule controls) resolve via `EventToPluginContext` (`event_id`/`event_name` in
  `UiBindings.cs`, `ui::buttons_by_event`);
- some report fields read by their section heading (medical, squad dynamics, club vision,
  transfer history), whose values are reported as shown;
- the `radars[].stats` keys of the opposition report, which are the labels as shown;
- the meeting closing option on `TeamSpeakToDynamicCard` (`career.rs`): "End Meeting" resolves
  through `label_ids.rs`, while "Terminar conversa" / "End Conversation" has no label id
  and falls back to its literal text (with `continue-text` as the structural exit);
- the gender rows of the Advanced Setup team choice screen's league dropdown ("Homens" /
  "Mulheres", and the possessive "Men's" / "Women's" FM27 draws on that screen, `profile.rs`
  `advanced_club`): keys into `label_ids.rs` with no captured id yet, so they match in Portuguese
  and English. No id can be captured for them yet because `tools/lang/literals.py` stops at the
  first `#[cfg(test)]` in `profile.rs` and never scans the module. The level is found by
  structure, and in any other language the row is taken by its place (men's first);
- two MLS player-action entries (`mls.rs` `game_mls_salary_cap_adjust` and
  `game_mls_waiver_claim`): `Adjust Salary Cap Impact` / `Ajustar impacto do tecto salarial` and
  `Claim Player From Waivers` / `Recrutar Jogadores dos Dispensados`. They are built dynamically
  in the player context menu (no `ActionID` in the subtab action list, no menu entry binding, and
  `ShowIDs` reported no tid), so they match by their Portuguese and English literals until a
  capture gives them a label id or binding identity;
- the scouting entries used by `game_scout_team` (`Scout Player (Any Scout - For 1 Week)` /
  `Observar jogador (qualquer olheiro - Por 1 Semana)`, `Fully Scout (Any Scout - Until
  Extensive Knowledge)` / `Observar totalmente`, and `Report` → `Assign Scout` / `Relatório` →
  `Destacar Olheiro`), also built dynamically in the player context menu without subtab
  `ActionID` or menu-entry bindings, so they fall back to PT/EN literals (and accept an
  explicit `path` override) until a capture provides ids.

A tool that reports a label as a key uses a fixed English key instead (`opposition_report`'s
`manager` and `next_match`).

## Desktop fallback

`linux_ui.py` is the sensor and hand of last resort on this Hyprland desktop: it lists windows,
captures one with `grim`, clicks, presses keys and types with `wtype`. The release tarball
contains the Rust binaries. For the fallback, point `FM_UI_DRIVER` at the checkout's
`desktop/linux_ui.py`, and set `FM_UI_PYTHON` if you need a different Python 3 interpreter.

Clicks go through `vptr`, a virtual pointer, not the shared cursor, so the person at the keyboard
cannot steal the press between the move and the button. It binds
`zwlr_virtual_pointer_manager_v1` and sends an absolute motion plus the button as a separate device;
the physical cursor never moves. Build it once next to the script:

```sh
cd desktop
wayland-scanner client-header wlr-virtual-pointer-unstable-v1.xml vptr-protocol.h
wayland-scanner private-code  wlr-virtual-pointer-unstable-v1.xml vptr-protocol.c
cc -O2 -o vptr vptr.c vptr-protocol.c $(pkg-config --cflags --libs wayland-client)
```

The driver refuses to act unless the window is visible on its monitor and the point is inside it.
Use it only for what neither the save nor the bridge can do.

## Reference

- [`API-MAP.md`](API-MAP.md) — the managed API of the build, resolved by name from the IL2CPP metadata.
- [`BEPINEX-NOTES.md`](BEPINEX-NOTES.md) — upstream `MadDogFG/fm27-assistant-mcp` architecture notes on BepInEx 6 / IL2CPP.
- [`INBOX-PLAN.md`](INBOX-PLAN.md) — how the inbox is reachable in-process, and what is native-only.
- [`injection-spike.md`](injection-spike.md) — the retired DLL injection, VM image tooling, UnityFS reader and OCR probe
  (the code is in git history before this move).
- [`../../plugin/README.md`](../../plugin/README.md) — the FmAgent C# plugin: bridge ops, layout and live observations.

## Licence

Scoutr is MIT (`LICENSE` at the repository root). `wlr-virtual-pointer-unstable-v1.xml` and the
`vptr-protocol.*` files generated from it come from the wlr-protocols project, MIT, copyright ©
2019 Josef Gajdusek; their copyright and permission notice is retained in the XML and generated
files.

### National manager and career actions (Part of #164)

These routes use FM's **visible** UI. They do not inspect player attributes or write the save.
Use `tools/list` for the schemas. All mutations have a no-dispatch preview by default; add
`"apply":true` only after checking the target, outside a live match. Names are exact, not fuzzy.
No confirmation is retried. If an apply reports `not_confirmed`, check the game before trying again.

| Tool | Starting state and result |
|---|---|
| `game_national_pool_read` | Open the national manager's pool or squad and choose `view: pool\|squad`. Lists **rendered** player names, not all players in the database or a whole scrolled list. The club's Internationals report is not a national pool. |
| `game_national_squad_manage` | From the open national pool/squad, request `call_up` or `remove` and an exact `player`. Looks for a player-specific action; requires positive membership or a changed action on read-back. |
| `game_inbox_mark` | Pass one stable `message_id` from `game_inbox_list` and `read`, `unread` or `important`. The plugin resolves the ID in the manager’s native inbox, not by title or index in a partially hydrated page. Read/unread use news events. **Limitation on FM 27 (builds `27.2.1+2536568` and `27314995`):** `FM.GamePlugin.dll` defines no important/star/pin event and `PortalMessagesTool` exposes no per-message star toggle (`NewsItemIsImportant` is engine-assigned); `important` attempts a channel update that does not verify a change. Do not retry it. See [the evidence and audit](inbox-important-check.md#what-would-establish-support). No message is opened. An already-correct flag is a no-op; a write is verified only by a fresh native read of the flag on the same ID. |
| `game_tactic_slot_manage` | Keep the tactic picker visible with the requested slot active. Slot management reads only that picker and refuses incomplete or ambiguous evidence rather than navigating. Use `duplicate` with the Add dropdown’s **Copy Tactic**, or `delete` with the active slot’s **Clear Slot**. If Copy Tactic opens the captured source submenu, the tool selects the exact active tactic from a complete one- or two-row menu. With two occupied slots it first checks whether the loaded DLL supports the guarded source operation; an older DLL is refused before opening the menu. The guarded operation rechecks both captions and the picker on the game thread, then submits the verified native row, not its label or list position. Two picker reads must show exactly one new destination slot; after a two-source row press, the destination must also be active with a copy-derived title. The observed captions are `Copy of: <source>` in EN and `Cópia de: <source>` in PT. If the source stays active, only the new slot number is visible: `destination_name` is null, and no claim is made about tactic contents. The tool does not switch slots to inspect a copy. The last slot cannot be cleared. `rename` (+ `new_name`) needs a real rename control: file **Save** and **Load…** are not slot rename. |
| `game_team_selection_preset` | On team selection, use **Quick Pick → Manage Team Line-up → Save Team Selection / Manage Selection / Use Selection `<name>`**. `save` and `load` take `name`; `rename` also takes `new_name`. Save refuses any visible duplicate `Use Selection <name>` / `Usar selecção <name>` row, verifies the saved name in `TacticsManageTeamSelection`, and closes it via `Ok`. Rename selects the unique row in `TacticsManageTeamSelection`, presses `Rename`/`Renomear`, fills `GenericModalDialog` (`Rename Team Selection` / `Renomear selecção da equipa`), verifies two stable manager read-backs, and closes via `Ok`. Load presses the unique `Use Selection <name>` / `Usar selecção <name>` row and verifies two stable `squad_read` lineup snapshots (`lineup_changed`, `pitch_filled`, `bench_filled`). |
| `game_staff_advert_applicants` | Reviews the managed club's advert applicants from the native `DebugJobCandidatesInfo` property (`action: review`, default) and previews or dispatches one `offer_interview` (`EventFmxOfferJobInterview` 893546033, target `Human`), `contract_decision` (`EventFmxMakeContractDecision` 1113151354, target `Human`) or `select` (`EventFmxTransferActivityPersonSelectionStaff` 2051367284, target `Human.Club`) against a verified `candidate_index`, with an optional `expect_candidates` count guard. Fail-closed: nothing is sent while the game delivers no countable applicant list, and a reported count that disagrees with the delivered items is refused. FM27 build `27314995` did not open the property channel on the club, so `dispatched` would confirm delivery only, not correctness. |
| `game_staff_adverts_manage` | No arguments lists active adverts from the club's job centre. If a `GenericModalDialog` is visible before a read or appears while it runs, this refuses the obscured result and does not navigate behind the dialog. A change to the Job Centre's visible path, name or ancestry on retry or read-back also refuses the result. On FM27 when `JobCentreCard` renders the combined `jobs-table` vacancy board (`VacancyBoard`), the tool queries the bridge `staff_adverts_list` op (`HumanJobCentreCreatedAdvertsCount`, `HumanJobCentreCurrentAdvertsCount`, and `HumanJobCentreCurrentAdverts` filtered by `Team.Club == Human.Club`), requires a complete read with zero unresolved rows and matching count, rechecks Job Centre lineage and modal state, and returns `scope: native_job_centre`, `verified: true`, `summary.owner_verified: true`. Legacy bridges without `staff_adverts_list` still fail closed (`vacancy_board_only`). On the already-open Staff Search **Job Board** tile in the observed Portuguese or English layout (singular and plural counters), when the Job Centre is not open, it reads the visible created and global counters (`scope: visible_job_board_summary`) without navigating, leaves `total: null` and does not verify club ownership. To remove, pass `action: remove` and the exact `advert`; FM27's `JobCentreCard` exposes no remove button and live `EventFmxRemoveJobAdvert` probes had no observable effect, so removal remains fail-closed unless a bound own-club list with a real remove control is present. |
| `game_cup_draw` | From the draw invitation/competition, `open`; then `start`, `next_team`, or `draw_all` on the draw screen. No auto-advance or automatic replay. Requires a changed draw state/result. |

**Validation boundary:** the earlier 14/14 live check is not evidence for these seven tools.
Screen identities in this section are *candidate bindings*, tested with offline fixtures, not
a captured FM27 national-manager career or cup draw. An unrecognised skin, missing inline action,
recycled row, open unrelated dialog, or virtualised list without a complete count may result in a
refusal. In particular the current bridge cannot address an arbitrary news reference for a typed
flag update: it must find that message's own visible control. For live acceptance, capture the
national pool, a selected call-up, the inbox row flags, the active tactic's menu, the presets
dialog, one current staff advert and a pending draw in isolated PT and EN experiment saves.
Do not promote these rows to live-proven coverage based on unit tests.

### Visible opponent, projection and career controls

These five tools read **rendered** FM data. Affiliates can open the managed club’s own card;
report readers can switch tabs inside the open report. They never substitute a different club or use save data to fill gaps in a scout report. The existing
`game_opposition_report_read` opens the next opponent's report; open the report you
actually want before calling `game_opponent_report_read`.

When **Overview** or **Visão geral** is already selected and its next-opponent
identity and rendered fields are stable, `game_opponent_report_read` returns the
owned visible overview (`scope: visible_opponent_overview`) without pressing or
switching tabs. No structured analysis section is inferred from that snapshot.

If Goal Analysis content is already visible but its selection cannot be confirmed,
or that selection changes while reading, the reader refuses without switching tabs
or returning stale sections. Before fallback navigation, it checks again that no
Goal Analysis content is visible or selected. A tab caption alone does not count
as visible content. This boundary is covered by simulated-bridge tests.

After one automatic press on Goal Analysis, the reader waits for the selected
control and its own visible content to agree before reading it, then rechecks
both before returning data. It does not retry the press or return Goal Analysis
data as the result of a different fallback tab. A late or unconfirmed view does
not supply counts. This post-press boundary is simulated-bridge tested.

On an already-selected Goal Analysis tab, the fallback reads existing named
goal and assist sections only inside one visible Goal Analysis pane. It
rechecks the selected tab and pane and ignores cells from the rest of the report.
This adds no new chart readings or directional inference.

In **Formation Analysis → Tactical Data** (captured English `5-2-3 DM Wide`) or
**Análise da Formação → Dados Tácticos** (captured Portuguese layout), keep the subtab
selected. The reader checks the named pitch slots and their displayed position labels
twice. `visible_expected_tactics` returns the eleven displayed name/position pairs,
formation and note under `analysis_expected_tactic`. It does not resolve player IDs,
assign roles, read historical tables or switch tabs. Other layouts are not inferred.

In **Formation Analysis → Expected Tactical Style** or
**Análise da Formação → Estilo Táctico Esperado**, `visible_expected_tactical_style`
returns the named style, literal description and the two visible instruction groups.
The outer tab, subtab and both phase headings must agree on one captured locale.
The captured layout has four owned visible rows per group; other layouts, partial
or changing reads, and mixed headings fail closed without switching tabs. These
are displayed instructions, not canonical settings or proof of unshown rows.

In **Goal Analysis → Assists** or **Análise dos Golos → Assist.**, keep the pane open.
`visible_assist_type_panels` returns the two literal headings in `analysis_assist_panels`,
each with seven label/count pairs and any visible summary prose. The selected tab,
panel headings and type labels must match one captured language. The counts come
from the same row as their labels, not the unlabelled map or numbers in the summary.
The tool does not sum them, populate canonical directions or change tabs.

In **Goal Analysis → Positions** (captured English layout), leave Positions selected.
`visible_goal_position_panels` returns the two literal headings in `analysis_position_panels`.
Each panel has 14 `positions` with a `label` and a `count`, including visible zeros.
The label and count must belong to the same named diagram item on both reads.
Missing, mixed or changing panels fail without switching tabs. These are not totals,
a predicted lineup or canonical `goals_for` / `goals_against` sections.

In **Goal Analysis → Goals** (captured English layout), leave Goals selected.
`visible_goal_timing_panels` returns the literal Scoring and Conceding headings
in `analysis_goal_timing_panels`, each with seven labelled Goal Times counts.
The reader checks that every count shares its time range's physical row and
verifies the selection and two complete readings. It does not interpret
unlabelled areas, read scrollable Goal Types, add totals or fill canonical sections.

| Tool | Visible input / result |
| --- | --- |
| `game_opponent_report_read {}` | Identifies the open report's expected XI, tactical style, formations, goals for/against, assists for/against and set pieces by section. Only rendered cells are returned; `not_rendered` identifies the rest. On the already-selected Team Analysis tab, read only the observed layout (two radars with eight stable rendered label/value pairs each, verified in Portuguese and English), without changing tabs. Each pair must come from the same binding. In the already-selected Formation Analysis tab, read the captured Portuguese and English in-possession and out-of-possession formation-usage tables if their physical headers and cells align and the opportunity column is corroborated by the game's feedback class. Unconfirmed variants fail closed. These historical figures do not predict the upcoming formation or XI. They are separate from the structured sections. On an already-selected Goal Analysis tab with no identified sections, fail closed without selecting a different tab, as verified in the English Goals view. Two charts with the same time intervals are not evidence of which team scored. In other views, if needed, select an identifiable analysis tab. Text from an identified active tab or from the overview is never presented as a predicted XI. |
| `game_finances_projection_read {}` | From the club’s finances card, the reader selects Projections if necessary. If only the overview exposes an end-of-season projection, it is returned separately, without inventing annual rows; when the bridge accepts nested `club_values` paths, the reader then fills annual rows from the native `ClubReference` projection references (`ProjectionBalance`, `ProjectionTurnover`, `ProjectionExpenditure`, `ProjectionTotalWageCosts`, `ProjectionTransferBudget` for `EndOfSeasonOne`–`Three`) plus `NetDebt` and `TransferDebt`, returning `scope: native_club_reference_projection`, `amount_format: game_raw` and `complete_five_years: false` for the three-season horizon. Native rows keep the game's own raw numeric string form (`DynamicNumber`) and the exact `ThisSeason` label, never a reformatted currency string; a season without `ThisSeason` is skipped, never invented. UI annual rows retain displayed seasons, currencies and formatting. Absent debt is null, never assumed zero. |
| `game_affiliates_manage` | `list` (default) opens the managed club’s Affiliates card if needed and reads affiliates. `propose` requires an exact visible candidate `club` and verifies it in pending proposals. `cancel` requires the active club name, `apply:true`, **and** `confirm_cancel:true`; the FM confirmation must identify that same club. |
| `game_playable_leagues_manage` | On Add/Remove Leagues, `list` reads available/playable/scheduled sections. `add` takes an exact visible `league`. It will not commit an unverified batch or unrelated pending change; successful scheduling does not mean the league is playable immediately. |
| `game_player_follow` | On the named player's profile pass `player` and `action:"follow"` or `"unfollow"`. Repeating the desired state is a no-op. A changed result requires the opposite control on that same profile. |

All three mutating tools preview by default and require `apply:true` to change the game.
If a panel is unbound, ambiguous, or missing a positive read-back, inspect FM before retrying:
a control may have been pressed but not confirmed. The club/league actions require some
screen-specific bindings; support for those layouts is tested with synthetic PT/EN fixtures,
not a claim of live verification. Use an experiment save and verify both languages before
promoting these rows in the coverage matrix.

### NewGen flags (automatic classification)

`game_newgen_flags {"screen": "current" | "player_database" | "squad"}` reads the three NewGen
flag properties (`UniqueId`, `Regenerated`, `IsPersonFemale`) from the `FM.UI.PersonReference`
records the open screen binds, through the bridge `newgen_flags` op. Read-only: nothing is
clicked, sent or written. It returns one row per bound person that answered at least one channel,
with `unique_id`, `is_newgen` and `is_person_female`, `truncated` when the bindings scan hit its
node, person or time budget, a `note` when the screen binds no person at all, and refuses a read
the game did not finish. The flags come from the game's own records; a person whose channel does
not answer is reported without that field rather than guessed.

### Recruitment evidence: work permits, trials, contracts and named shortlists

- Open the **specific player's** report and the relevant details before calling
  `game_work_permit_read { "player": "…" }` or `game_trial_read` with the same argument.
  `game_work_permit_read` also reports `fields.speak_to_available` from `WorkPermitSpeakTo` when
  its native fallback runs and that property exists.
  The tools return displayed values verbatim and identify unavailable fields. No raw person
  record, saved game or undisplayed forecast is used. Missing evidence is not “no trial”, a
  guaranteed permit, or a zero application cost. Use the existing inbox flow for a GBE item;
  these reads do not file applications, appeal or make/end trial offers.
- In Player Search, expose the club, division and **contract** expiry columns. For example:
  `game_expiring_contracts_read {"league":"Premier League","managed_club":"Arsenal","as_of":"2027-01-31","months":3,"date_order":"dmy"}`.
  This checks the visible rows up to and including 30 April. When the results table has a
  virtualised `SIScrollView`, it scrolls through viewports up to `max_pages` (default 20, 1–200)
  and reports `pages_scanned`, `scroll_max` and `truncated`; it deduplicates rows across pages.
  It excludes the given club and reports how many rows could not be classified. It will not
  reinterpret a loan expiry, guess a date format, change the current search or claim to have
  searched the whole league.
- Scout a whole team or a batch with `game_scout_team`. Pass `players` (1–50 names) or
  `club` (with optional `save`) to read the squad names from the newest save, then choose
  `mode`: `short` runs `Scout Player (Any Scout - For 1 Week)`, `full` runs `Fully Scout
  (Any Scout - Until Extensive Knowledge)`, and `assign` uses `Report` → `Assign Scout` →
  `scout`; `path` overrides the mode with explicit menu labels. A dry run (the default)
  returns `planned_count`; applying requires `expect: planned_count`, answers each player's
  scouting dialog, includes `scouting_budget_remaining` when the range card is readable on
  apply, and stops on the first failure with completed/remaining details.
- Open the Player database first (`game_player_search`), then use `game_player_search_filter` to save,
  load, reset or delete a named filter scope (`action`: `save`/`load`/`reset`/`delete`,
  `scope`: `filter`/`attributes`/`conditions`, `name`). A dry run reports the native event IDs;
  `apply: true` dispatches `EventFmxSearchSetName` + `EventFmxFilterStore*` for save,
  `EventFmxFilterRestore*` for load, `EventFmxSearchReset` for reset and `EventFmxResetFilter` for
  delete, returning dispatch receipts plus the Player database edit-search label read back before
  and after (`verified` is true only when that label changed; otherwise the saved filter state is
  reported as unconfirmed).
- `game_scout_fixture {}` previews the manager's bound next fixture: it resolves the unique
  `Human` `PersonReference` and `Human.Team.NextFixture` `FixtureReference` without dispatching.
  With `apply: true` it dispatches `EventFmxHumanScoutFixture` and compares
  `MainTeam.ScoutedTeamReports` before and after, reporting `verified: true` only when the list
  changed (otherwise `dispatched: true` and a note). Only `fixture: "next"` is supported.
- Open Shortlists (`RecruitmentShortlistTool`). `game_shortlists_list {}` returns the active
  name and currently bound choices. `game_shortlist_select {"name":"Portugal U21"}` previews a
  switch (add `"apply":true` to apply once and verify the active title). `game_shortlists_manage`
  creates (`action:"create"`, `name`, `apply:true`) via `create-shortlist-button` →
  `CreateShortlistDialog` (`TextField` read-back + `Ok`, refusing duplicates) or deletes
  (`action:"delete"`, `name`, `confirm_delete:true`, `apply:true`) via `shortlist-options-dropdown`
  (`Delete Shortlist` / `Apagar Lista Preferencial`) → `GenericModalDialog` confirmation (refusing
  default shortlists and unexpected dialog titles), confirming the resulting active title and full
  list on independent read-backs. FM27 exposes no shortlist rename control on `RecruitmentShortlistTool`.

Issue [#164](https://github.com/27mfp/fm-scoutr/issues/164) records binding/property names,
not a PT/EN live capture for each layout. These tools are covered by synthetic tests; on an
unsupported layout they refuse to guess. No production playthrough result is implied.
