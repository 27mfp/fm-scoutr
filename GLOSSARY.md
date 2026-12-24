# Scoutr

Scoutr reads Football Manager saves, writes verified copies with fixed-width edits and manages
live FM27 careers through the game bridge. This glossary is shared by the workspace and its docs.

## The save file

**Save**:
One `.fm` file holding a **career** at an **in-game date**.
_Avoid_: savegame, game file, save file (as a noun for the data inside it)
_(`Container`, `crates/fm-core/src/save/container.rs`)_

**Career**:
The name the save's own container stores for the playthrough (`Carlos Silva - Benfica`), which is
what the window groups saves by and what backups and restores check for a match.
_Avoid_: save name, profile, playthrough, manager name
_(`Container.save_name`, `snapshots.save_name`, `SaveEntry.name` — the field names are inherited
misnomers; the value is the career)_

**Live save**:
The `.fm` the game writes while a career is open (`state/current.fm` in the scout folder), as
opposed to a **snapshot** in the catalog. It is a file, not a catalog import.
_Avoid_: live snapshot, current save (when the catalog sense is meant)

**Experiment save**:
A disposable copy of a **save** that a live test opens in the isolated desktop.
_Avoid_: test career, investigation save

**Save rotation**:
What the game's autosave does to the **save** a career was loaded from or last saved as: it writes
that save's name and shifts the older copies to `(v02)` and `(v03)`. Observed on the test install
(2026-12-01), where a fixture that was played on did not survive three autosaves.
_Avoid_: autosave overwrite, backup (the game's own "last save overwrite backup" is another file)

**Save identity**:
The handful of facts read from two metadata sections without decoding any table — game, **build**,
database version and **in-game date**.
_Avoid_: metadata, header, info block
_(`SaveInfo`, `crates/fm-core/src/save/info.rs`)_

**Build**:
The game version string a save carries, e.g. `27.0.0+2493426`, split into edition, build and build
number; **layouts** are registered per build.
_Avoid_: version (for build), patch level
_(`GameVersion`, `FM27_REGISTERED_BUILD`)_

**Database version**:
The installed data-database version string in `game_info`, which is a different fact from the
**build** and is never used to choose a **layout**.

**In-game date**:
The football calendar date the save holds inside, which can lag or lead the machine's clock and is
never shifted across time zones.
_Avoid_: game date, clock (when the displayed clock is meant)

**Displayed clock**:
The **in-game date** taken from `save_game_summary`'s structured clock rather than `game_info`'s,
because `game_info` can retain the previous simulation day.
_(`info.rs`, "the clock the game displays")_

**File write time**:
When the machine last received a write to the `.fm` file; a second, independent fact beside the
**in-game date**, and the one that makes a save "newer than its snapshot".
_(`SaveEntry.modified`)_

**Container**:
The file's outer structure — a 26-byte header, a run of Zstandard **frames**, and a trailer holding
the **directory** — which is layout-free and the same for every build.
_Avoid_: archive, wrapper
_(`Container::open`)_

**Directory entry**:
One record in the trailer directory: a name, an extension and the frame's offsets and sizes. The
directory lists about 1,384 of them; the reader models the 220 in its root list.
_Avoid_: record, node, file_

**Frame**:
One Zstandard frame: the unit the reader bounds a decompression by, and the unit the writer copies
byte for byte when it is not the one being replaced.

**Section**:
A **directory entry** that carries data the readers decode (extension `.dat` or `.cmt`); every other
entry is a per-match file. `fm info` reads `game_info` and `save_game_summary`; `game_db` is the
232 MB section nearly every table is decoded from.
_Avoid_: region, block, table, chunk
_(`DirectoryEntry::is_section`)_

**Region**:
A contiguous byte range read as one unit — either a **section**'s own frame or a gap the directory
leaves between sections. A section is a region; not every region is a section.
_Avoid_: gap (as a synonym), slice
_(`Region`, `Container::region`)_

**Unlisted region**:
A **region** the directory does not name, called `unlisted_after_<entry>` after the entry before it;
the fixture calendar and the season archive live in one.
_Avoid_: unnamed block, orphan frames
_(`UNLISTED_REGION_PREFIX`, `Container::unnamed_regions`)_

**Layout**:
The per-**build** data — offsets, widths, tags and plausible ranges — that says what a **region**'s
bytes mean. Offsets are data, not logic, so layouts are generated from `fmsave` and never
hand-edited.
_Avoid_: schema, spec, struct
_(`crates/fm-core/src/save/layouts.rs`)_

**Section schema**:
The number in a section's head that names that section's shape for a build (`game_db` is 4000);
this, not the build string, is how a **borrowed layout** is chosen.
_Avoid_: version, schema version (that one belongs to the catalog)

**Registered build**:
A game build with **layout** constants of its own in this reader (`27.0.0+2486695` and
`27.1.1+2511875` for FM27; the second shares every registration with the first except the club
table, whose finance block grew five bytes).

**Borrowed layout**:
The **layout** an unregistered **build** is read with — the nearest registered build's, chosen by
**section schema** — under which anything that differs is reported per table rather than guessed.
Writes refuse a borrowed layout unless explicitly allowed.

**Table**:
One of the 32 named record sets the game exports and this reader decodes (`players`, `clubs`,
`player-season-history`), addressed by name and returned as one JSON object per row.
_Avoid_: dataset, entity, catalog table, table widget
_(`crates/fm-core/src/tables/mod.rs`, `IMPLEMENTED`)_

**Ported** (native):
A **table** this reader decodes itself. "Native" and "ported" mean the same thing; the opposite is
"not ported", which is reported as missing rather than as an empty table.
_Avoid_: implemented, supported, done
_(`is_implemented`, `NOT_PORTED`)_

**`fmsave`** (the reference):
The Python save library this reader is checked against field by field; it is a validation oracle
only and is never shipped, invoked or required at runtime.

## The catalog

**Catalog**:
The single SQLite file (`~/.local/share/fm-scoutr/catalog.sqlite3`) that holds imported
**snapshots**, their indexed rows, their compressed payloads and the name search. It also keeps
the **Chat**'s **conversations**.
_Avoid_: store, database, DB, cache
_(`Catalog`, `crates/fm-store` — the crate name is history; the thing is the catalog)_

**Snapshot**:
One import of one **save** into the **catalog**: that save's rows as of the **in-game date** it
held, appended and never updated in place.
_Avoid_: save, import, dump, backup, live save
_(`Snapshot`, `snapshots` table)_

**Committed snapshot**:
A **snapshot** whose import transaction finished, and which another connection may therefore read
while a later import runs.

**Source**:
The canonical path of the `.fm` file a **snapshot** was imported from; the key that lets the window
match a save row to its snapshots and the prune filter to its history.
_(`snapshots.source`)_

**Import**:
The act of appending a **snapshot** to the **catalog**, and the button that does it. Its product is
a snapshot; its cost is up to a minute and about 400 MB.
_Avoid_: ingest, load, sync

**Prune** (retention):
Deleting all but the newest N **snapshots** of each **source**, then vacuuming; never a side effect
of an **import**, because a comparison may be about to read one.
_Avoid_: cleanup, purge, delete
_(`fm catalog-prune`, `crates/fm-store/src/prune.rs`)_

**Row key**:
The columns a table's schema declares as naming a row's identity, used to group rows across two
**snapshots**; a table with none is compared by content alone and says so.
_Avoid_: primary key, id, uid
_(`TableDiff.key`, `Error::NoRowKey`)_

**Row hash**:
The first eight bytes of the SHA-256 of a row's JSON, written beside the row at **import** so two
**snapshots** can be compared without decompressing payloads.
_(`row_hash`, `crates/fm-store/src/compare.rs`)_

**Ordinal**:
A row's position in its **snapshot**'s table, used only as an index for single-row lookups (the
profile drawer), never as identity.
_(`(save_id, ordinal)`, `Error::WrongCatalog`)_

**Profile drawer**:
The panel a row click opens over the Players, Clubs or Staff table, showing the person or club's
archived records from the selected **snapshot** while the table stays mounted underneath.
The player drawer also stages **fixed-width edits**.
_Avoid_: popup, modal, detail page

**Catalog table**:
A SQLite table inside the **catalog** (`snapshots`, `imported_tables`, `players`); distinct from a
**table** read out of a save, and the thing `fm catalog-tables` lists.
_Avoid_: store table, sqlite table, db table

## Writing a save

**Patch**:
A set of **fixed-width** field edits applied to one **save**'s `game_db`, written to a new file.
_Avoid_: edit, change, modify
_(`fm patch`, `fm_core::patch`)_

**Field**:
A named number a patch may write, at the offset and width the reader decodes it, with a range the
value must fit (`ability.current`, `attribute.<name>`, `condition`, `left_foot`).
_Avoid_: property, column, attribute (except `attribute.*` names)
_(`Field`, `patch::FIELD_NAMES`)_

**Fixed-width edit**:
A write that replaces bytes in place inside one section and changes no length; the only kind this
project performs, because a variable-length edit moves every following byte of a 232 MB section.

**Variable-length edit**:
A write that would change a section's length — a name, adding or removing contract clauses, a
transfer between clubs — and is deliberately unsupported rather than attempted without a copy of
the game to check against. Fixed-width contract and loan fields (`contract.wage`, `contract.start`,
`contract.end`, `contract.squad_status`, `loan.end`) are **fixed-width edits**.

**Rewrite**:
The container write path: copy unedited frames verbatim, recompress the replaced section, patch the
directory's own numbers where they lie, and rename the finished file into place.
_Avoid_: write, rebuild, re-encode
_(`crates/fm-core/src/edit/rewrite.rs`)_

**Staging file**:
The hidden `<out>.writing` / `.staging` file a write lands in before the rename, so a failure
part-way never leaves a half-written save under the target name.
_(`STAGING_PREFIX`)_

**Verify** (verification):
Comparing the written file with its source and allowing a difference only inside the byte ranges
the caller meant to change.
_Avoid_: check, diff, validate
_(`rewrite::verify`)_

**Read-back**:
Re-decoding a written field through the same reader that decoded it, before a patch reports
success — the check that the bytes mean what the caller asked for, not merely that they differ.

**Journal**:
The JSONL record of a patch: a header with both files' **digests**, then one line per edit with the
section, offset, width and the bytes either side.
_Avoid_: log, changelog
_(`crates/fm-core/src/edit/patch/journal.rs`)_

**Digest**:
A whole file's SHA-256, recorded by a **journal** and by **undo** to refuse a save whose bytes moved
since.

**Undo**:
Writing a restored copy from a **journal**, after checking the journaled output's **digest**.
_Avoid_: revert, rollback
_(`fm undo`, `journal::undo`)_

**Backup**:
A byte copy of a whole **save**, one folder per save, with the **in-game date** and a UTC stamp in
the name and the **career** tag checked on retention.
_Avoid_: copy, archive, history
_(`fm backup`, `crates/fm-core/src/backup.rs`)_

**Restore**:
Putting a **backup** back, after verifying it is whole, names the same **career**, and is not older
than the save it replaces (unless forced); a copy of the replaced save is kept.
_(`fm restore`, `backup::restore`)_

**Preset**:
A named group of **field** operations (`Match fit`, `Potential at least 170`, `Physical +1`,
`Technical +1`), resolved against the values the save already holds, so `AtLeast` never lowers and
`Add` clamps. The built-in ones ship with the reader; a **custom preset** is one saved in the
window's Bulk panel or with `fm presets save`, kept in `custom-presets.json`.
_Avoid_: template, macro, bulk action
_(`fm_core::patch::builtin_presets`, `fm_store::custom_presets`)_

**Write gate**:
The check that refuses a **patch** on a **borrowed layout** until the caller acknowledges it.
_(`--allow-borrowed-layout`)_

**Apply phase**:
One of the four steps a **patch** or **preset** goes through — reading players, writing the copy,
**verify**, **read-back** — named to a caller as each starts, so a window can say where a
seconds-long write stands.
_Avoid_: stage, progress step
_(`fm_core::patch::Phase`, `apply_with_progress`)_

## The window

**Human manager**:
The person the save records as the player, by a stored selector (person id + 1); only the first is
ever read.
_Avoid_: user, gaffer, manager (alone)

**Club gender**:
Whether a club plays men's or women's football: the club record's `gender_code`, `0` men's and
`1` women's. A free agent has none. Players hides the other gender's clubs by default.
_Avoid_: sex, women's flag
_(`clubs.gender_code`, **Men only** / **Women only** toggle)_

**Managed club**:
The club the **human manager** runs, read from the `managed-clubs` table by its FM club UID and
matched to players by UID rather than by name.
_Avoid_: my club, current club, favourite club
_(`managed_clubs.rs`, **My club** filter)_

**Squad**:
Every player the **managed club** holds — senior, youth and loaned. "First team" is a filter on
**team slot**, never a second sense of squad.
_Avoid_: team, first team, roster

**Team slot**:
The number on a player row saying which of a club's teams he is in; the senior team is slot 0, so
"first team only" is a filter on it rather than a separate read.
_(`players::team_slot`)_

**Table widget**:
The virtualized `Table` component the window renders rows into; not one of the game's **tables**.
_Avoid_: table (alone, in UI prose)

**Graphics pack**:
A folder of portraits and crests with a `config.xml` mapping FM UIDs to files, read rather than
guessed by filename.
_Avoid_: facepack, skin, library
_(`crates/fm-app/src/graphics.rs`)_

**Base graphics**:
A **graphics pack** built from the game's own bundles by `tools/gen/import-base-graphics.py`,
indexed before any downloaded pack so official artwork wins.

**Shortlist**:
The players a reader has starred in Scoutr, kept per **career**. The live shortlist is the
game's own list, which the app can import or change through the **game bridge**.
_Avoid_: favourites, watchlist, bookmarks
_(`crates/fm-app/src/shortlist.rs`)_

**Raw unit**:
A number as the save stores it (wages, values, reputation), which display preferences may format
but never rewrite in exports, backups or the catalog.
_Avoid_: internal value, base value

## The agent surface

**Chat**:
The window's conversation with a **chat agent** about the open career, answered through the
**tool registry** under a host policy that pins the **fog of war** and, by default, hides write
tools.
_Avoid_: assistant (the game's assistant manager), AI agent (a player's agent, `FmAgent`)
_(`crates/fm-app/src/chat/`; ADR 0015)_

**Conversation**:
One thread of the **Chat** with a **chat agent**, kept per career in the **catalog** with the agent's session id so it can be resumed.
_Avoid_: chat history, thread (alone), session (the agent's own id for it)
_(`chat_conversations` table, `crates/fm-store/src/chat.rs`)_

**Chat agent**:
An AI program the user already has and has logged in to — Claude Code, Codex, Antigravity (`agy`) or any
other ACP agent — that the **Chat** starts over ACP. Not a player's agent and not `FmAgent`.
_Avoid_: agent (alone), bot, assistant

**Proposal** (Proposta):
A change the **chat agent** suggests instead of making: a registered write tool, the arguments it
would take and a one-sentence summary, recorded by the read-only `chat_propose` tool and shown in
the **Conversation** as a card. Opening it fills the Manage form; the write is then previewed,
passes the **write gate** and is confirmed like any other. Nothing is written until the user does
that.
_Avoid_: suggestion, draft, pending write, action (the engine's word for a tool run)
_(`crates/fm-mcp/src/chat_propose.rs`; ADR 0015)_

**Signal** (Sinal):
Something on **Home** worth a question, worked out by Scoutr from the dashboard without the **Chat**:
contracts ending within six months, injuries, suspensions, the next match. Each opens the **Chat**
with a question already written.
_Avoid_: alert, insight, notification
_(`home_signals` in `crates/fm-app/src/app/chat.rs`)_

**Fence** (Vedação):
What keeps a **chat agent** to Scoutr's tools: the client's refusal of every other tool's permission
request and its stop on a foreign call that runs unasked, plus what each preset removes or locks in
the agent at startup. A custom agent has only the client's part.
_Avoid_: sandbox (a Fence also covers the agent's own tools and mode), allowlist (alone), guard
(the code module `guard.rs` is one part of it)
_(`crates/fm-app/src/chat/guard.rs`, `hook.rs`, `mod.rs`; ADR 0015)_

**Tool registry**:
The list of tools `fm-mcp` advertises — each tool's schema, title, hints and whether this build
wires it to a backend — with one entry per tool in `crates/fm-mcp/src/tools/`. Not the SQLite
**catalog**.
_Avoid_: tool catalog (it reads as the catalog), tool list (when the registry is meant)
_(`TOOLS`, `crates/fm-mcp/src/tools/mod.rs`)_

**Backend**:
One of the three ways `fm-mcp` can answer a tool call — **save reader**, **game bridge**, **desktop
fallback** — chosen per tool by the boundary rules.

**Save reader**:
The `fm-core` path: opens a `.fm` and answers from it with no game running; the only backend whose
answers are reproducible.
_Avoid_: parser, offline mode

**Game bridge**:
The TCP channel (`127.0.0.1:27127`, one JSON object per line) to a BepInEx plugin running inside the
game, which answers what the save does not hold: live objects, the UI tree, the inbox, actions.
_Avoid_: API, socket, RPC, plugin
_(`crates/fm-mcp/src/game/bridge.rs`)_

**Bridge op**:
One request kind on the bridge (`{"id", "op", ...}`), deliberately not enumerated in the Rust
client, so a new op needs no client change and a late reply is never mistaken for another call's.
_(`docs/architecture.md`, bridge protocol)_

**Bridge primitive**:
A **bridge op** that only touches the game on its own thread and carries no football meaning
(send an event, read the bindings tree, build a record, open a panel, save, find, press or set a
UI control). Every feature is
composed from these in Rust; anything else on the bridge is a legacy composite op.
_Avoid_: plugin feature, game API, command
_(ADR 0011)_

**Manager profile**:
The in-game manager a new **career** is started with: name, pronoun, nationality, birthplace,
playing career, qualification, styles and personality, and the coaching and mental attributes the
game derives from them. It lives in the game's profiles screen, not in a save, and one profile can
start many careers.
_Avoid_: profile on its own, manager, account, save
_(`crates/fm-mcp/src/game/profile.rs`, `game_manager_profile_create`)_

**Continue flow state**:
What the game's continue button waits on before it advances the calendar (`ContinueFlowState`:
`CanContinue`, `Messages`, `NeedAction`, `Fixtures`, `Tactics`, `SubmitTeam`, …), as `game_state`
reports it in `flow_state`. Only `CanContinue` advances; every other state is something to clear
first.
_Avoid_: game state (that is the whole `game_state` read), continue state
_(`plugin/Ops/Continue.cs`, `game_continue`, `game_advance`)_

**Inbox blocker**:
A message `game_advance` stops on and leaves to the caller: one that holds the **continue flow
state** and needs a screen (an **induction** wizard, a team meeting), or a decision, a new message
whose responses choose something for the club (an injury treatment, an **incoming offer**, a
player asking to talk). The only messages it answers itself are press conferences. A message with
no responses that clears once read is not a blocker.
_Avoid_: blocking message, popup
_(`crates/fm-mcp/src/game/career.rs`)_

**Staff advice**:
A card a staff member attaches to a message ("Conselho de Treino", "Conselho táctico"): groups of
items, each naming a subject (a player or a staff member), the advice and an action that takes it
("Iniciar Treino Individual", "Adicionar Tarefa de Preparadores"). `game_inbox_view` lists the
items; `game_advice_apply` takes their actions.
_Avoid_: suggestion (the game's own element names say Suggestion; the word in our docs is advice),
recommendation (the game's word for a scouting list)
_(`crates/fm-mcp/src/game/advice.rs`)_

**Induction**:
The "Introdução" messages a new **career** opens with (squad, tactics, set pieces, responsibilities,
…). Each can be declined silently, except the ones whose only action opens a wizard: the tactics
wizard (`game_tactic_create`) and the set-piece wizard (`game_set_pieces_setup`).
_Avoid_: tutorial (the game's `TutorialDialog` is a different thing), onboarding

**Match day**:
The run of screens from the fixtures list to the result — team selection, the start dialog, the
match loading screen, team news, team talk, the line-ups and the match — that `game_match_play`
walks. By default it skips the match screens through the team selection's own instant result. `game_state` reports `phase` `in_match` while one of the match screens is open.
_Avoid_: match flow, game day
_(`crates/fm-mcp/src/game/match_day.rs`)_

**Team meeting**:
A conversation with the squad on `TeamSpeakToDynamicCard`, held round by round with `game_meeting`,
which also holds one-on-one meetings and quick chats (`QuickChatDynamicCard`).
It is **concluded** when the game's end option closes it; leaving by the exit keeps its message
waiting, and reopening it resumes where it stopped.
_Avoid_: team talk (the pre-match speech on **match day**), squad meeting
_(`crates/fm-mcp/src/game/career.rs`)_

**Venue**:
Where the managed club plays a fixture: home, away or neutral, the fixtures list's one-letter column.
It orients a result: the list prints the home side's goals first, so at a neutral venue the club's
own score is not known from the list.
_Avoid_: ground, side
_(`crates/fm-mcp/src/game/match_day.rs`)_

**Pick record**:
The record a **selection slot**'s dropdown sends to pick a player. It names an action, the player
and the slot the player goes into.
_Avoid_: pick payload, option, slot record

**Clear record**:
The record a **selection slot**'s dropdown sends to empty the slot ("Retirar da Posição"): the
action and the slot, no player. `game_lineup_clear` sends it.
_Avoid_: clear payload, unpick

**Selection slot**:
One of the positions on the team selection screen, numbered by the game's team-selection index
(0 is the goalkeeper, then up to 10). It is not a **team slot** and not a position in a stored
tactic.
_Avoid_: slot (alone), position, lineup slot

**Tactical role**:
What a **selection slot**'s player is told to do in one **phase**: with the ball ("Função CPB",
the game's `InPossessionRole`) or without it ("Função SPB", `OutOfPossessionRole`). Each slot has
one of each, and the roles on offer depend on the slot's position. The game stores each as a single
bit of its flags enum, which the team selection reads back as `IPRole` and `OOPRole`.
_Avoid_: function, duty, player role (alone)

**Phase**:
With the ball (in possession) or without it (out of possession): the two halves of a **tactical
role**.
_Avoid_: mode, side

**Team sheet**:
The team selection screen's player table read by name: the eleven in **selection slot** order, the
bench ("S1" to "S9", selection index 10 + n) and the players left out, each with shirt number,
positions and status badge; `game_team_sheet` reads it.
_Avoid_: lineup list, squad table

**Squad registration**:
The list of players the club has registered for its competitions, sent from the registration card
("Inscrição do Plantel"). A player off the list shows "NIn" on the **team sheet** and cannot be
picked. While the registration window is closed the card locks the rows it will not let change.
_Avoid_: inscription, squad list
_(`crates/fm-mcp/src/game/registration.rs`)_

**Squad number**:
The shirt number a player wears, from 1 to 99, chosen on the squad numbers screen ("Numeração") and
sent with its confirmation; no two players share one.
_Avoid_: shirt (alone), kit number

**Active tactic**:
The one of the club's three tactics (slots 1 to 3 on the tactics screen's picker) that the team
selection fields and the match is played with; `game_tactic_choose` sets it. It is not the main
tactic the training is built on ("Principal Táctica Treinada", set from the tactic's own menu with
"Definir como Principal…"), though the two should agree.
_Avoid_: current tactic, selected tactic

**Scout report**:
One row of the recruitment screen's "Relatórios de olheiros": a player the scouts recommend, with
age, club, positions and role, a transfer value range, a grade and the game's recommendation word.
`game_recruitment_read` reads them all.
_Avoid_: shortlist (the game's "Lista Preferencial" is a different list), scouting list, target
_(`crates/fm-mcp/src/game/recruitment.rs`)_

**Recruitment focus**:
A standing brief on the recruitment screen's "Foco de Recrutamento" (`RecruitmentFocusTool`): a
named search (positions, regions or competitions) with a priority, and the scouts and analysts the
club assigns to it. `game_scouting_focus_manage` creates, renames, completes and staffs one.
_Avoid_: scouting assignment, scouting task (the game's "Tarefas" card lists focuses by scout)
_(`crates/fm-mcp/src/game/scouting.rs`)_

**Scout assignment**:
One scout on one **recruitment focus**, chosen in the focus editor's scout picker
(`RecruitmentFocusAssignScoutAnalystDialog`); `assign_scout` and `unassign_scout` change one at a
time. Not a player being scouted, which is a **scout priority**.
_Avoid_: task, mission
_(`crates/fm-mcp/src/game/scouting.rs`)_

**Scouting range**:
The package ("Âmbito de Observação", `ScoutingRangeCard`) that sets which players the club's
scouting covers, from the whole world to only those its staff already know, at a monthly cost to
the scouting budget. `game_scouting_manage` with `section: range` chooses one.
_Avoid_: scouting coverage, scouting package (alone)
_(`crates/fm-mcp/src/game/scouting.rs`)_

**Scout priority**:
One player in the ordered list of players the scouts are asked to watch ("Prioridades do Olheiro",
`RecruitmentScoutPrioritiesCard`), optionally filtered to one scout. `game_scouting_manage` with
`section: priorities` moves, prioritises or cancels one.
_Avoid_: scouting target, scouting list
_(`crates/fm-mcp/src/game/scouting.rs`)_

**Player database**:
The recruitment screen's "Base de dados de Jogadores" (`PlayerSearchReport`): every player the
club's scouting knows, filtered by the conditions of its search card. `game_player_read` and
`game_transfer_offer` use its "Nome" condition to reach a player who is not in the scout reports.
It is narrower than the save, which `save_transfers_search` reads whole.
_Avoid_: player search, scouting database
_(`crates/fm-mcp/src/game/recruitment.rs`)_

**Transfer offer**:
A bid for another club's player, made on `TransferOfferTool` from the player report's transfer menu:
a fee or the **director of football's advice**, as a transfer or a loan: on a transfer any
**additional fees** and **transfer clauses**, on a loan its **loan terms**, **loan clauses** and
**loan options**. `game_transfer_offer` sends one; the other club
answers in the inbox days later. While it is out the club can **withdraw** it.
_Avoid_: bid (in tool names), deal, proposal
_(`crates/fm-mcp/src/game/recruitment.rs`)_

**Withdraw** (a transfer offer):
Take back a **transfer offer** that is out, before the other club accepts it. The game's player menu
lists the action under Transferência ("Cancelar Proposta de Transferência", "Withdraw Transfer
Offer") only while an offer is out, and asks before it runs; `game_transfer_offer_withdraw` runs it.
A withdrawn offer cannot be restored, and in every run so far the offer card for that player then
opened locked, taking no new offer.
_Avoid_: cancel (the game's Portuguese word, which elsewhere means leaving a card unsent), retract
_(`crates/fm-mcp/src/game/player_actions.rs`)_

**Additional fee**:
Money a **transfer offer** pays beside its fee: instalments every 6 or 12 months, or a sum after
league games, per league game, after caps, after a number of league goals, a player in exchange, or
a bonus for a competition feat or a player award. Each is a row of the card's fees section, chosen
from its add dropdown; `game_transfer_offer` sets them through `fees`.
_Avoid_: add-on, bonus (one kind of it), instalment (one kind of it)
_(`crates/fm-mcp/src/game/recruitment/offer_terms.rs`)_

**Transfer clause**:
A condition of a transfer beyond the money: a sell-on percentage of the fee or of the profit, a
buy-back price, a wage contribution, a friendly, selling a player first, or the terms of a loan
back.
Proposed on a **transfer offer** (the card's clauses section; `game_transfer_offer` sets them
through `clauses`), and once the deal is done, read with `game_transfer_clauses_read`.
_Avoid_: **contract clause** (that is the player's contract), condition
_(`crates/fm-mcp/src/game/recruitment/offer_terms.rs`)_

**Loan term**:
One of the rows every loan offer carries: the monthly fee while the player is used and while he is
not, the share of his wage paid in each case, and the loan's duration. They are set, never added or
removed; `game_transfer_offer` sets them through `loan_terms`.
_Avoid_: loan fee (one kind of it), wage contribution (that is a **transfer clause**)
_(`crates/fm-mcp/src/game/recruitment/offer_terms.rs`)_

**Loan clause**:
A condition of a loan in its "Cláusulas de Empréstimo" section: the agreed playing time, the
preferred positions and roles with and without the ball, and what its add menu offers (an option to
buy, competition and award bonuses). `game_transfer_offer` sets them through `clauses` on a loan.
_Avoid_: **transfer clause** (that is a permanent transfer's)
_(`crates/fm-mcp/src/game/recruitment/offer_terms.rs`)_

**Loan option**:
A yes-or-no permission of a loan in its "Opções de empréstimo" section, present as a row or not:
cup games, recall by the parent club, no early termination, games against the parent club's B
team. `game_transfer_offer` adds or removes them through `loan_options`.
_Avoid_: **loan clause**, setting
_(`crates/fm-mcp/src/game/recruitment/offer_terms.rs`)_

**Loan recall**:
Ending early a player's loan through his transfer menu — either recalling a player out on loan
("Retornar do Empréstimo" / "Recall From Loan") or terminating a loan in ("Terminar Empréstimo" /
"Terminate Loan"), both exposed under `PersonRecallPlayerFromLoan` (`ActionData["0x7265636c"]`
distinguishes `loan_out` from `loan_in`). The menu enables it only when the loan can be ended now.
`game_loan_recall` runs it.
_Avoid_: cancel loan, return
_(`crates/fm-mcp/src/game/player_actions.rs`)_

**Offer to clubs**:
Proposing one of the club's own players to other clubs, for a transfer or a loan, from the
"Oferecer via TransferRoom" ("Offer via TransferRoom") card in his transfer menu. The clubs are
chosen from the card's categories (interested clubs, pitch opportunities, affiliates,
human clubs). The clubs answer in the inbox within days. `game_player_offer_to_clubs` runs it.
_Avoid_: pitch, advertise, transfer listing (that is the player's transfer status)
_(`crates/fm-mcp/src/game/recruitment/offer_to_clubs.rs`)_

**Clause activation**:
Using a clause the club holds on a player, from his actions menu: triggering a **contract clause**
that extends his contract ("Activar Cláusula de Prolongamento do Contrato"), or making the offer a
buy-back **transfer clause** allows ("Fazer Proposta de Recompra"). The game asks first; a buy-back
offer then waits for the other club's answer. `game_clause_activate` runs it.
_Avoid_: exercise, invoke, trigger (alone)
_(`crates/fm-mcp/src/game/player_actions.rs`)_

**Director of football's advice**:
What the director of football says on a **transfer offer** before it is sent: whether the scouts
rate the player, whether the budget covers him, an opening offer and a ceiling, and suggested
instalments and clauses; "Usar sugestão de …" fills the offer with them.
_Avoid_: staff advice (that is a card on a message), suggestion
_(`crates/fm-mcp/src/game/recruitment.rs`)_

**Contract negotiation**:
The `ContractNegotiationTool` card where a contract's terms are agreed with a person (staff
approached through **staff advice**, or a player after an accepted **transfer offer** or for a renewal): role,
wage, start date and length, bonuses and clauses. `game_contract_negotiate` reads, signs or cancels
it; after signing, the person may still give a final decision later. A player's agent negotiates in
stages, the promises before the contract. Changed terms or promises are proposed first ("Sugerir
Termos", "Sugerir Promessas"): the person answers, possibly with their own terms, and the stage is
agreed only when signed as it then stands.
_Avoid_: contract offer, signing
_(`crates/fm-mcp/src/game/recruitment.rs`)_

**Contract term**:
One row of a **contract negotiation** card, read by `game_contract_negotiate` as `term_rows`: a
main term (wage, loyalty bonus, agent fee, contract length) or one of the **contract bonuses**,
**contract clauses** and **promises** listed under it. A row shows an amount, a choice from a list,
or nothing. The main terms cannot be removed, and of the rows under them only those with a delete
button can. `set_terms` changes one by its label.
_Avoid_: add-on, condition
_(`crates/fm-mcp/src/game/recruitment/contract_terms.rs`)_

**Contract bonus**:
Money a player's contract pays when something happens: per appearance, goal, assist or cap, as an
unused substitute, or for a competition or award. Added from the card's "Adicionar bónus" menu at
the contract stage; `game_contract_negotiate` adds them through `bonuses`.
_Avoid_: additional fee (that is a **transfer offer**'s), add-on
_(`crates/fm-mcp/src/game/recruitment/contract_terms.rs`)_

**Contract clause**:
A condition of a player's contract: a yearly wage rise, a relegation wage drop, seasonal landmark
bonuses, an extension after league games or at the club's option, a release clause, a sell-on
percentage, an injury release. Added from the card's "Adicionar cláusula" menu at the contract
stage; `game_contract_negotiate` adds them through `clauses`.
_Avoid_: transfer clause (that is the deal between clubs)
_(`crates/fm-mcp/src/game/recruitment/contract_terms.rs`)_

**Promise**:
What a club undertakes to a player at the promises stage of a **contract negotiation**: playing
time in a season, the captaincy, set pieces, strengthening the squad, the club's aims. Added from
the same card's add menu, which lists promises in place of bonuses at that stage;
`game_contract_negotiate` adds them through `promises`. The playing time and start date the stage
opens with are rows this tool neither reads nor sets.
_Avoid_: pledge, condition
_(`crates/fm-mcp/src/game/recruitment/contract_terms.rs`)_

**Youth intake**:
The yearly arrival of the club's new youth players. Before the intake day the squad screen's
"Camadas Jovens" -> "Candidatos da formação" page shows its preview (a verdict and, per position,
how many prospects come and how good they look); from the intake day it lists the candidates, each
a player the **player actions menu** can sign or release. `game_youth_candidates_read` reads it.
_Avoid_: youth candidates (that is the page), newgens
_(`crates/fm-mcp/src/game/youth.rs`)_

**Player actions menu**:
The player report's "Acções" button: a cascading context menu of every action the game offers on
that player at that moment, in folders (Plantel, Tempo de Jogo Acordado, Transferência, Contrato,
Treino, Interacção, Vários…). What it offers depends on the player, the club and the date: an MLS
player out of the transfer window offers release at the end of his contract
("Dispensar no final do contracto") but no immediate termination. `game_player_action` reads it
and runs one action by its **menu path**.
_Avoid_: context menu (in tool names), right-click menu
_(`crates/fm-mcp/src/game/player_actions.rs`)_

**Menu path**:
The labels from a **player actions menu**'s first level to one action, e.g.
`["Contrato", "Dispensar no final do contracto"]`.
_(`crates/fm-mcp/src/game/player_actions.rs`)_

**Label id**:
A label's id in the game's string table (`TranslationManager.Translate`). The same id draws the
same label in every client language, so a flow that names a label by its Portuguese text matches
it in any language through the ids generated for that text. The game's ShowIDs switch draws each
label as `id:text`, which is how ids are captured.
_Avoid_: translation key, string id
_(`crates/fm-mcp/src/game/labels.rs`, ADR 0013)_

**Action tile**:
One of the large buttons a screen shows for the manager's own actions, such as the club screen's
transfer and wage budget, responsibilities, board request, advert and advice tiles
(`HumanActionsControlPanelBlock`). Its name is built from game data and has no **label id**, so a
flow finds the tile by the USS class on its `action-icon` (`game-concepts-transfer_large`).
_Avoid_: card, shortcut
_(`crates/fm-mcp/src/game/club.rs`)_

**Secondary tab**:
An entry in a primary screen's tab bar (`SecondaryTabsList`) or in the dropdown one of its tabs
opens, such as Plantel -> Equipa Principal -> Departamento Médico. Each opens a panel through the
game's `SelectSubtabEvent`, sent with the panel's `PanelID` and, for most entries, the object the
row is bound to (the club, the manager). Flows send that event themselves, so the tab is never
pressed.
_Avoid_: subtab (except in the game's own event name), submenu
_(`crates/fm-mcp/src/game/secondary_tabs.rs`)_

**Opposition report**:
The scouting report on the next opponent, under Tácticas -> Adversário: its overview (the
opposing manager's formation, mentality, pressing and marking, the notable players, the news) and
five more tabs. Read, never written.
_(`crates/fm-mcp/src/game/opposition.rs`)_

**Data Hub**:
The game's match and squad analytics, under Tácticas -> Central de Dados: key conclusions with
radars and per-player highlight cards, then tabs for the last match (xG), team, players,
formation, goals and set pieces. Read, never written.
_(`crates/fm-mcp/src/game/opposition.rs`)_

**Set-piece routine**:
One numbered routine on the set-piece screen ("Jogada N"): the instruction it gives each slot,
A1-A4 in the box, C1-C2 creators and D1-D3 defensive recoverers (each with a fallback). Distinct
from the set-piece takers (`game_set_pieces_manage`), who take the kick. Which player fills a
slot is not chosen per slot: the game takes it from the slot's category and the **set-piece
priorities**, and the **starting-eleven preview** shows the result.
_Avoid_: set-piece plan
_(`crates/fm-mcp/src/game/set_piece_routines.rs`)_

**Set-piece taker**:
A player ranked to take one **set-piece type**, in a left-foot and a right-foot list; a penalty
taker is ranked in the single list on the penalties screen. Added from the squad list beside the
takers, and reordered or removed in place (`game_set_piece_takers_manage`,
`game_penalties_manage`). While set pieces are delegated to a staff member the screen shows no
takers until the manager takes control. The set-piece screen shows takers only on attacking corners
and free kicks, none on throw-ins or when defending.
_Avoid_: kicker, set-piece specialist
_(`crates/fm-mcp/src/game/tactics.rs`)_

**Set-piece wizard**:
The six steps the game asks after the manager takes control of set pieces, each with the staff's
suggestion marked
("Sug. da Eq. Técnica" / "Staff Preference"); confirmed, it builds the default routines. While a
staff member is responsible, the set-piece screen names that person instead and shows "Assumir Controlo"
/ "Take Control"; once pressed the wizard has no way out, stays on its step until finished, and
the screen showed no way to hand set pieces back (`game_set_pieces_setup`).
_Avoid_: set-piece setup screen, delegation wizard
_(`crates/fm-mcp/src/game/career.rs`)_

**Set-piece type**:
What a set piece's routine and **set-piece takers** belong to: "Cantos", or a type
inside the "Livres" or "Lançamentos" folder of the set-piece type menu ("Largo", "Terço central"),
the same menu on the takers popup and the set-piece screen. Named alone or as "Folder / Type".
_Avoid_: set-piece category, set-piece kind
_(`crates/fm-mcp/src/game/tactics.rs`)_

**Set-piece priorities**:
The squad ranked once per set-piece category (attacking: Ameaças Aéreas, Ameaças na Grande Área,
Criadores, Recuperadores Defensivos; defending has its own) in the "Reordenar a sua equipa" popup,
and the order of the categories, which decides where a player ranked in several goes; that order
starts with the set piece's taker, fixed. The attacking ranking was seen shared by corners and wide
free kicks. The game's tooltip says a category's instructions go to its best-ranked available
players, the first instruction to the best, and a move swapped two players' instructions in the
starting-eleven preview (`game_set_piece_priorities`).
_Avoid_: set-piece assignments, set-piece roles
_(`crates/fm-mcp/src/game/set_piece_priorities.rs`)_

**Starting-eleven preview**:
The set-piece screen's "Mostrar 11 titular" view: the current routine played by the tactic's
starting eleven, each player beside the instruction given to that player, and the taker. While it
is on, the routine's rows and the delivery, aim and taker fields are hidden. Read, never written.
_Avoid_: lineup preview
_(`crates/fm-mcp/src/game/set_piece_routines.rs`)_

**Transfer status**:
Whether one of the club's own players is on the transfer list ("Na lista de transferências") or the
loan list ("Disponível para empréstimo"), and his asking price, set on the player report's
"Situação de transferência" page; the page also counts the clubs interested in him.
`game_transfer_status` reads and sets it.
_Avoid_: sell, transfer listing (as a noun), availability
_(`crates/fm-mcp/src/game/recruitment/selling.rs`)_

**Incoming offer**:
Another club's offer for one of the club's own players, arriving as an inbox message ("… propõe
troca com o Houston", "… faz oferta de … por …") and opened by "Ver Prop.". A trade is read on
`TradeOfferTool`: what each club gives, and the director of football's verdict. In the MLS it is
often a trade of players, draft picks and General Allocation Money. A cash offer opens
`TransferOfferTool`, the **transfer offer** card: the fee, the **additional fees** and **transfer clauses**, and the
director's notes; a loan offer opens the same card with its **loan terms**. `game_trade_offer`
reads, accepts or rejects either, and answers a cash or loan offer with a **counteroffer**.
_Avoid_: bid (that is our **transfer offer**), proposal, trade proposal
_(`crates/fm-mcp/src/game/recruitment/trade.rs`)_

**Counteroffer**:
Our answer to an **incoming offer** that sends other terms back instead of accepting or
rejecting it: the terms are edited on the offer's own card and sent with "Negociar Proposta"
("Negotiate Offer"); on an MLS **trade reply** the `TradeOfferTool` builder's `give`/`receive`
items are edited and sent with "Make Offer". The offer is then "Negociada" in the transfer
activity, and the club replies with a new incoming offer. `game_trade_offer` with
`action: counter`.
_Avoid_: counter-proposal, negotiation (that is the contract's), suggest terms (that is the
director's own terms, "Sugerir Termos")
_(`crates/fm-mcp/src/game/recruitment/trade.rs`)_

**Trade request**:
In an MLS career, our own offer of one of the club's players to the other MLS clubs, opened from
his report's "Pedir para trocar para outras equipas da MLS" ("Offer for trade with other MLS
clubs"). It opens `TradeOfferTool` with no receiving club: what we give (the player and the
minimum value of the offers we accept), and one action, "Fomentar o negócio" ("Instigate
Trade"), that **shops** him to the league. Interested clubs answer within days with "… propõe
troca com o Houston" messages. `game_trade_offer` with `action: shop`.
_Avoid_: trade offer (that is another club's **incoming offer**), listing
_(`crates/fm-mcp/src/game/recruitment/trade.rs`)_

**Trade reply**:
Another MLS club's answer to our **trade request**, arriving as a "… propose trade with
Houston" or "… keen to trade with Houston" inbox message with a Trade Details attachment.
`game_trade_offer` reads it with its inbox options (`View Offer`, `Reject`, `Accept`), answers it
by dispatching the verified inbox option, and `action: counter` opens `View Offer`'s
`TradeOfferTool` builder to edit its items and send a **counteroffer** with "Make Offer".
_Avoid_: dynamic-card reply, trade response, counter-proposal
_(`crates/fm-mcp/src/game/recruitment/trade.rs`)_

**Draft room**:
The MLS draft panel `CompetitionTransfersDraftTool` (CompetitionSite → Ins And Outs → Draft),
showing the round, the next club to pick, the prospect table and the actions `See Next Pick`,
`Skip to your next pick`, `Draft`, `Pass / Finish` and `Complete Draft`. `game_mls_draft` opens
it, reads the state and prospects, and presses the supported actions, including `draft_player`
(select a named prospect row and press `Draft`) and `auto_draft` (choose an **Assistant's Pick**
entry and draft the recommended prospect).
_Avoid_: draft board, draft screen, SuperDraft room
_(`crates/fm-mcp/src/game/mls.rs`)_

**Assistant's Pick**:
The draft room's slot 5 dropdown listing the assistant's recommendation types (`Assistant's
Pick`, `First Team`, `Hot Prospect` and position filters); choosing one shows the recommendation
in an `NPCBubbleFrame` bubble naming the prospect. `game_mls_draft` with `action: auto_draft`
uses it to draft that prospect.
_Avoid_: auto-pick (that is the action name `auto_draft`), draft suggestion
_(`crates/fm-mcp/src/game/mls.rs`)_

**Contract-budget adjustment**:
The MLS contract negotiation step that spends GAM or TAM to clear the salary-cap warning before
the contract is finalised. `game_mls_contract_budget` previews or applies it through the contract
edit session's GAM/TAM events and verifies the warning disappeared.
_Avoid_: budget adjust, allocation edit
_(`crates/fm-mcp/src/game/mls.rs`)_

**Job market**:
The vacancies the manager can go for, on `JobMarketReport` ("26 Available Jobs"): one row per job
with the club, its competition, reputation, nation, league position and status ("Available",
"Applied"). Clubs and national teams share the table, and its `Filtrar` popover narrows it by job
type and job security. Selecting a row shows its **job advert**. `game_job_market_read` reads it.
_Avoid_: job centre (that is the staff adverts card), vacancies list
_(`crates/fm-mcp/src/game/club.rs`)_

**Job advert**:
The panel beside the **job market** for the selected row ("Fulham Managerial Position") with two
buttons, "Apply For Job" and "Declare Interest In Job". Neither asks a question nor can be
withdrawn; once pressed the button greys out (`game_job_apply`).
_Avoid_: application form, job offer (that is the board's offer to the manager)
_(`crates/fm-mcp/src/game/club.rs`)_

**Staff responsibility**:
One duty on the club's Responsibilities popup ("Hiring and Firing the Director of Football"),
held by one person shown with their job, picked from the row's staff dropdown and kept by the
popup's Confirm. Delegating or taking control of a whole group is
`game_staff_responsibilities_set`; giving one duty to a named person is
`game_staff_responsibility_assign`.
_Avoid_: duty, role (that is the tactical role), delegation (for the person picked)
_(`crates/fm-mcp/src/game/club.rs`)_

**Mentoring group**:
Players grouped on the Mentoring card to learn from one another ("Mentoring Group 1", "3/3"). Its
players are ticked in the group's editor and kept by Confirm; the game greyed Confirm out for two
players and capped the group at three in the live check (`game_mentoring_manage` creates,
deletes or has the assistant assign groups; `game_mentoring_group_set` sets one group's players).
_Avoid_: mentor group, mentoring pair
_(`crates/fm-mcp/src/game/training.rs`)_

**Training calendar**:
The month of sessions on the training Overview ("Training Schedule", "December 2029"): weeks from
Monday, each day with three session slots, a match or travel taking a slot, and days already past
greyed out. A slot's press opens the session card for its week. `game_training_schedule_set`
with a date moves the calendar to that month and reads or sets one slot; the month is told apart
by its days, since its name is in the client's language.
_Avoid_: training schedule (for one week), planner
_(`crates/fm-mcp/src/game/training.rs`)_

**General training control**:
Who sets the **training calendar**: the manager, or the assistant when general training is
delegated. Then the session card's Confirm asks "Do you want to take control of general
training?" with "Yes, but only this once", "Yes, and take control of all general training" and
Cancel; `take_control` on `game_training_schedule_set` answers it, and without it the change is
cancelled and refused.
_Avoid_: training delegation (for the question itself), training responsibility
_(`crates/fm-mcp/src/game/training.rs`)_

**Desktop fallback**:
The `desktop_*` tools that screenshot, click, type and press keys on the Linux desktop through
`desktop/linux_ui.py`; a fallback for what has no bridge op, never an alternative path to one.
_Avoid_: screen scraping, UI automation, driver

**Virtual pointer** (`vptr`):
The separate input device the desktop fallback clicks with, so a hand on the physical mouse cannot
land the press somewhere else.
_(`desktop/vptr.c`)_

**Live editor** / **live attach**:
An external tool that edits the running game's memory (Touchline27, fm-editor).
_Avoid_: cheat tool, editor

**Fog of war**:
What the manager may know in the game: scouts' knowledge, attribute ranges, no hidden attributes
and no current or potential ability. With the fog **on**, an analysis uses only that; with it
**off**, it also uses the save's full truth. The user chooses each time an analysis starts.
_Avoid_: scouting mode, knowledge level, realism mode
_(`FULL_TRUTH_TOOLS`, `crates/fm-mcp/src/instructions.rs`; the `fm-scoutr-analysis` skill)_

**Locator**:
What a flow uses to find a game control: a binding path, an event id, an element's name, type,
USS class or panel, or an index inside a named container. Never the control's display text.
_Avoid_: selector, label match, finder
_(ADR 0012)_

## Process

**Gate** (overloaded):
Prefer the specific words: **write gate** (borrowed layout), **plausibility bounds**
(`GateBounds`), **differential harness** (the `fmsave` comparison), and **CI check** (the workflow
gate). "Gate" alone means nothing here without one of those.
