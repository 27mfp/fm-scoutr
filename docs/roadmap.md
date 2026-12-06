# Roadmap

The checklist of what the agent surface covers in the live game, and its coverage score, is
[`progress.md`](progress.md).

1. **Done** — container, save identity, section digests, differential harness.
2. **Done** — generated layouts, then `players`: record location and 47 of its 54 keys,
   byte-verified against the reference on two saves.
3. **Done** — `clubs`, the club index nearly every later table joins through, and the table
   registry that lets a port add itself without editing the CLI.
4. **Done** — `stadiums`, and `staff` including the contract-chain decode it needed.
5. **Done** — unnamed container regions, `fixtures`, and both stadium home-club keys.
6. **Done** — `contracts`, `suspensions`, and all player contract and loan fields.
7. **Done** — league tables, competition rules, injuries and injury types, season history,
   season stats, and match stats.
8. **Done** — SQLite table schemas, WAL, FTS5 name searches, and per-table import progress.
9. **Done** — shared read session, batched season data, competition and stage metadata.
10. **Done** — `nations`, `facilities`, `sponsorships`, `finances`. 20 of 32 tables.
11. **Done** — bind projected columns from the decoded values instead of parsing each row's
    JSON in SQLite: 33 s → 29 s import, payload 484 → 376 MB.
12. **Done** — GPUI shell with save discovery, import progress and a virtualized players table
    with filters and CSV export, reading committed snapshots.
13. **Done** — `affiliates`, `transfer_windows`, the tagged-stream walk they share, and
    competition names from a supplied `database_id,name` map (22 of 32 tables).
14. **Done** — club and staff views in the window, sharing one virtualized table, with the
    archived-row fallback that lets a migrated catalog show the cells its columns cannot hold.
15. **Done** — the last 10 tables: job vacancies, managed clubs, staff lists, training,
    mentoring, tactics, set pieces, selections, officials and the squad planner. All 32 tables
    `fmsave` exports are now decoded here, and the sweep is 32 of 32 tables compared on all
    eight saves (the two build-scoped ones on the two saves that register their layout).
16. **Save management — compare, back up, restore, prune.** `fm compare` reports what two
    committed snapshots differ by, per table and per field, without reading a save;
    `fm backup` and `fm restore` keep byte copies with a retention policy and refuse to lose
    progress; `fm catalog-prune` bounds the catalog's own growth. The window compares and manages
    saves too, as its fourth and fifth tabs.
17. **Editing — the first writable fields.** `fm patch` writes a player's ability and attributes
    into a copy, verifies every unedited section byte-identical, and reads the value back. **Still
    open:** variable-length edits (names, contracts, transfers between clubs), the other entities
    a save holds, and an edit surface in the window. The game loading a written save is no longer
    an open question: it does.

Disk was at 94% with about 24 GB free when that was measured; it is at 88% with 47 GB free
now, with the `target` tree at 6.0 GB. The catalog's growth is now bounded by the retention
policy above rather than by disk luck: the three snapshots the comparison was measured on are a
1.2 GB catalog, and `fm catalog-prune --keep 1` takes it to 679 MB.

18. **Wave 1 — the everyday surface of a live editor, without the live attach.** Advanced player
    filters (age, wage, contract end, transfer value, familiarity, My club only), side-by-side
    player comparison, display currency and wage period, theme and interface scale, opt-in
    automatic imports, and the Wave 2 write foundation: a borrowed-layout write gate, more
    fixed-width fields (`condition`, `match_sharpness`, `transfer_value`, `height`,
    `reputation.*`, feet) and a JSONL patch journal with `fm undo`. See
    [`plans/archive/004-wave-1.md`](plans/archive/004-wave-1.md). Wave 2 added the window's editor; variable-length
    edits (names, contracts, transfers) remain open.

19. **Wave 2 — staged editing, bulk presets and undo.** The profile drawer stages fixed-width
    values and writes a verified copy with a JSONL journal; the Squad tab applies built-in presets
    (`Match fit`, `Potential at least 170`, `Physical +1`, `Technical +1`) to the first team or the
    whole club. `fm_core::patch::apply`/`apply_preset` provide the reusable writer, `fm bulk` and
    `fm presets` expose it on the CLI, and every applied edit keeps an undo path. Variable-length
    edits remain out of scope. See [`plans/archive/005-wave-2.md`](plans/archive/005-wave-2.md).

20. **Agent surface — MCP server, game bridge and desktop driver.** `fm-mcp` speaks MCP over
    stdio and answers from the save first, the live game second and the desktop last (ADR 0006).
    The BepInEx plugin runs in the game's own runtime and exposes the inbox, the UI tree and the
    bridge ops (ADR 0008); the desktop fallback drives Hyprland through `vptr` (ADR 0009).
    `game_continue` dispatches the game's own Continue flow (`continue_game` op) and reports the
    `ContinueFlowState` it stops in — proven live on the Inter Miami career (#14); `save_finances_read`
    reads the save's monthly finance series (#15), `game_inbox_list` triages the live inbox (#16),
    `game_debug_reference_fields` discovers the property vocabulary of any FM.UI reference (#17),
    `game_board_requests` reads the club's live board requests through the club chain (#17),
    `game_club_values` reads named live club values — the season's income, expenditure and wage
    spending come back as the game's own numbers (#18) — and `game_tactics_set` writes formation and
    mentality onto the live tactic, verified by the game's own read-back (#20), and
    `save_transfers_search` scans the save's players for transfer targets — 77 205 rows, the club's
    own excluded, strongest first. The second FM27 build, `27.1.1+2511875`, is registered too: the
    club row's finance block moved five bytes between the builds, and that one registration is
    what lets the newest career's club-dependent tables — finances included — decode; the whole
    32-table registry then agrees with `fmsave` on that save (284 of 284 comparisons).
    A cold start runs through MCP alone — `game_launch`, `game_state`, `game_load_career`,
    `game_open_panel` — and on the team selection screen `game_quick_pick`, `game_people` (the eleven
    and the bench, with identities) and `game_lineup_set` (a person into a slot by its
    `TeamSelectionIndex`, the slot dropdown's own pick event) and `game_lineup_clear` (the dropdown's
    clear, event 843400759) are proven live (#21). The **team sheet** (`game_team_sheet`), **squad
    registration** (`game_squad_register`) and **squad numbers** (`game_squad_numbers_set`) are
    composed on the `ui_*` primitives and proven live on the Houston career (2026-12-01). Both writes now
    run in Rust on the `send_event` primitive and confirm themselves by reading the selection
    back (ADR 0011's pilot); the other composite ops are still in the plugin. A new career starts
    through MCP too: `game_manager_profile_create` fills the profile wizard with given or random
    choices and returns the derived attributes, `game_new_career` stops on "choose a team", `game_new_career_club` picks the nation,
    league and club and starts creating the world, and `game_new_career_begin` opens the career for `game_save`,
    both composed in Rust on the `ui_find`/`ui_press`/`ui_set_value` primitives, which press game
    controls and never send pointer events. Playing on is composed the same way and proven live
    (2026-12-01, `docs/game/README.md`): `game_advance` clears the inbox until match day or an
    **inbox blocker**, `game_inbox_open_action`, `game_tactic_create` and `game_set_pieces_setup`
    clear the induction, and `game_match_play` plays a match by the team selection's instant result, without opening a
    match screen, and reads the score;
    `game_state` reports `in_match` during one. `game_inbox_view` reads a message's attachments
    (match analyses, scouting lists, reports) and its **staff advice**, and `game_advice_apply`
    takes the advice's actions; `game_tactic_choose` makes one of the three tactics the active one; `game_roles_read` and
    `game_role_set` read and set each slot's tactical role in both phases (plan 008).

21. **Done — Original live manager checklist (125 MCP tools at this milestone).** The actions in
    the original checklist were closed and exercised on the isolated FM27 session (2026-12-02):
    - **Plugin primitives (`plugin/`):** added `ui_hover` (`game_ui_hover`) and shadow-DOM
      `element.hierarchy` traversal (`h<idx>` path segments in `UiControl.cs`), unlocking
      `QuickChatDynamicCard`, `TeamTalkPanel` and `PressConferenceCard` without breaking existing paths.
    - **Tactics & set pieces:** `game_team_instructions_read`/`set`, `game_player_instructions_read`/`set`,
      `game_opposition_instructions_read`/`set`, `game_set_pieces_manage`, `game_penalties_manage`,
      `game_set_piece_takers_manage`.
    - **Match day:** `game_team_talk`, `game_match_sub`, `game_match_tactics`, `game_press_conference`,
      `game_match_report_read` (also orienting neutral-venue results via `PastMatchTeamReport`),
      `game_match_stats_read`, `game_match_shout`.
    - **Squad, club, staff, recruitment & training:** `game_squad_register`/`game_squad_numbers_set`
      (`ask_assistant: true` + `DontCloseOnConfirm` proven live), `game_squad_dynamics_read`,
      `game_player_talk`, `game_squad_planner_read`/`edit`, `game_squad_move_player`,
      `game_captains_manage`, `game_medical_read`, `game_promises_read`, `game_internationals_read`,
      `game_discipline_read`, `game_club_vision_read`, `game_budget_adjust`, `game_board_request_make`,
      `game_club_facilities_read`, `game_standings_read`, `game_supporters_read`, `game_job_market_read`,
      `game_career_manage`, `game_holiday_go`, `game_friendly_arrange`, `game_scouting_read`,
      `game_scouting_focus_manage`, `game_shortlist_read`/`manage`, `game_transfer_activity_read`,
      `game_transfer_clauses_read`, `game_transfer_history_read`, `game_staff_responsibilities_read`/`set`,
      `game_staff_responsibility_assign`, `game_job_apply`, `game_player_release`, `game_mentoring_group_set`,
      `game_staff_advert_place`, `game_staff_hire`, `game_staff_dismiss`,
      `game_training_intensity_read`/`set`, `game_training_schedule_set`,
      `game_individual_training_read`/`set`, `game_mentoring_manage`.
    - **Still open outside the live MCP surface:** variable-length edits in the `.fm` save writer
      (`fm-core`: names, contracts, transfers between clubs).

22. **Expand MCP coverage by action.** The updated [checklist](progress.md) records unimplemented
    live actions separately. Offline MCP tools now also expose native tables, catalog snapshots
    and comparison, backups, verified patches, presets and undo.

23. **Done — Standalone desktop career & save management (`fm-app` + `fm_mcp::engine`).** The
    desktop window (`fm-scoutr`) embeds the live-game and save-management engine directly
    in-process without requiring an MCP client or stdio transport. The eighth tab (**Manage**,
    `Alt+8`, plus sidebar **Manage Game**) exposes all 158 registered live and save actions across
    12 domain sub-tabs (Career, Inbox, Tactics, Match Day, Squad, Recruitment, Club & Board, Staff,
    Training, Save Tools, Diagnostics and searchable All Actions), a live bridge lifecycle bar with
    opt-in **Auto-poll (5s)**, **Blocker Alert Banner** and **Cancel** for waiting actions, a 2D
    tactical pitch view, interactive domain boards (Inbox, Tactics, Team/Opposition Instructions,
    Set Pieces, Match Day & Team Sheet, Squad, Recruitment/Transfers/Clauses/Scouting, Club Vision
    & Standings, Data Hub, Opposition Report, Staff & Responsibilities, Training & Intensity),
    schema-driven typed forms with structured array/object JSON editors (**Raw JSON** toggle) and
    two-step **Preview (Dry Run)** → **Apply** with `expect` batch guards, structured result
    tables, cross-tab live shortcuts, persistent **Edit History & Undo** in **Saves**, and
    **Settings → Live Game Bridge** (custom address, Fog of War, Auto-poll 5s, Steam launch
    helper, Bridge Doctor and BepInEx plugin preview/install).

24. **Done — Desktop Wave 2 (dashboard, fixtures, tactical solver, notes & workflow polish).**
    Expanded `fm-app` to ten tabs (`Alt+1`–`Alt+0`) plus a window-wide **Command Palette**
    (`Ctrl+K`) and English / Português UI localization:
    - **Home (`Alt+9`):** manager dashboard with next match, recent results, squad health
      (including offline active typed injuries and loaned-out counts), latest monthly finances,
      live bridge status with **Blocker Alert Banner**, and quick navigation.
    - **Fixtures (`Alt+0`):** managed club schedule with `All` / `Upcoming` / `Played` filters and
      clickable per-player match depth stats (`player-match-stats`).
    - **Players & Clubs:** bidirectional live **shortlist** sync (**Sync from Live Game**), player
      **profile drawer** FM **Role Suitability** badges (19 roles), multi-snapshot **Progression**
      across imported career snapshots, and per-career **Manager Notes** / **Club Notes**
      (`notes.json`).
    - **Squad & Editing:** offline **Injured** and **Loaned-out** counts, collapsible **Best XI &
      Roles** solver (19 roles across 6 formations with a 2D pitch and live lineup jump), full
      63-field multi-field **Custom Edit** drafts with atomic saved custom **presets**
      (`custom-presets.json`), direct player stat edit, and post-edit **Load edited copy in Live
      Game** (plus **Load in Live Game** in **Saves**).

25. **Still open:**
    - **Remaining live game actions (6 `missing` rows in [`progress.md`](progress.md)):**
      advanced career setup, changing or cancelling an existing friendly, deleting a recruitment
      focus, setting international participation restrictions, editing the code of conduct /
      applying sanctions, and managing full training schedules — each still needs verified UI
      **locators** captured in the isolated live FM27 session.
    - **Variable-length `.fm` binary writes (`fm-core`):** names, contracts and transfers between
      clubs remain out of scope for the save **patch** writer, which writes only **fixed-width
      edits** into verified copies.
