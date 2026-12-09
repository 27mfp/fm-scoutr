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
    into a copy, verifies every unedited section byte-identical, and reads the value back.
    Football Manager loaded a written copy during verification. The window gained an editor
    in Wave 2.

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

22. **Done — Platform, safety, analysis & set-piece hardening.** Offline MCP tools expose native
    tables, catalog snapshots and comparison, backups, verified patches, presets and undo. Merged
    and live-verified on `master`:
    - **Plugin bindings & startup (PR #109):** `ui_bindings` (subtab actions, response values,
      bindings depth 3 and `limit` 1..500) and opt-in `SkipIntro` (`FM_AGENT_SKIP_INTRO=1|true`
      or a `skip-intro` marker beside `FmAgent.dll`).
    - **Server-enforced fog-of-war & unified write guard (PR #111 / #52):** `server_fog_of_war_set`
      blocks full-truth `save_*` ability tools while fog is on or unset; `write_guard.rs` enforces
      `apply: false` default dry-run across every `read_only: false` tool, `expect` count agreement
      on batch writes, `dialog_accept` on `game_inbox_open_action`, and fail-closed `is_live_match`
      write refusal.
    - **Fog-on-safe analysis tools (PR #112 / #53):** `save_competition_rankings`,
      `save_match_depth_read`, and `game_tactic_effectiveness_read`.
    - **Plug-and-play setup across Linux & Windows (PR #113 / #54):** `fm-mcp setup`/`doctor`
      cover Linux (Steam + Proton + Flatpak) and Windows (native Steam) with native Rust ZIP +
      SHA-256 and verified prebuilt `plugin/dist/FmAgent.dll` + `FmAgent.build` sidecar.
    - **Set-piece gaps (PR #110 & #114 / #85):** `category_order` reordering and
      `action: "coach_assign"` in `game_set_piece_priorities`, `side: "left" | "right"` and
      secondary `held_by` in `game_set_piece_routine`, independent taker check in
      `game_set_piece_takers_manage`, and clean `precondition_failed` refusals for disabled
      buttons.

23. **Live-verified — Non-match capability gaps & live career dogfooding (170 MCP tools:
    `134 game_*`, `29 save_*`, `5 desktop_*`, `2 server_*`).**
    - **Six previously missing capabilities:** `game_scouting_focus_manage` `action: "delete"`,
      `game_friendly_cancel`, `game_internationals_manage`, `game_discipline_manage`
      (`code_of_conduct` and `sanction`; sanction live-proven on `Mamadu Queta` via
      `PersonDisciplinePlayer`), `game_training_schedule_manage` (full weekly schedule
      management), and `game_new_career_advanced` (Advanced Career Setup with `game_mode`,
      `database_version`, bilingual `database_size` `small` ↔ `Pequena`, playable nations, start
      date and options).
    - **Training & medical depth:** `game_training_coaches_manage` (coach assignments, assistant
      assign, clear, ratings/workloads), `game_player_training_manage` (new position, player traits,
      footedness, rest, coaching courses), and `game_medical_manage` (injury risk updates,
      injury/rest conversations, training rest, MLS injury list).
    - **Dogfooding discoveries (PR #117, #118 + full-season Liga Portugal career on
      `scoutr-dogfood-small`):** `game_finances_read` (`ClubFinancesCard` balances, season
      projection, transfer/wage/scouting budgets across small and 1920×1080 medium layouts, and
      monthly income/expenditure tables), `game_agent_offers_read` and `game_agent_offers_manage`
      (`RecruitmentAgentOffersCard` listing and single/`dismiss_all` dismissal),
      `game_player_search` (fog-of-war-safe live `PlayerSearchReport` with all 15 quick-filter
      slots), `game_budget_adjust` `kind: "scouting"` (scouting/transfer slider with clamped max
      probing), 1920×1080 fullscreen isolated-session rule (`tools/live/isolated-session.sh`), and
      8 live-caught fixes (`PortalScreen` `ResultContainer` score read-back beyond 12 ancestors and
      stale-path skip during post-match UI rebind, `create-focus-small-res-button`, virtualised
      `playertable` scroll in `open_squad_player_report`, `game_advance` `all_read_already`
      re-check and `open_inbox_with_button` fallback, `game_data_hub_read` narrow-window `Mais`
      overflow, and `game_finances_read` 1920×1080 medium-tile disambiguation).
    - **Partial-gap upgrades:** virtualised table scrolling (`scan_list`) in
      `game_mentoring_group_set`; optional `list_player` and `explore_offers` checkboxes in
      `game_player_offer_to_clubs`; `EventToPluginContext` (`event_id`/`event_name`) in
      `UiBindings.cs` plus `buttons_by_event` and `ActionID` resolution via `ui::subtab_action_label`
      across residual player actions (`game_player_release`, `game_transfer_offer_withdraw`,
      `game_loan_recall`, `game_clause_activate`, `game_player_offer_to_clubs`,
      `game_contract_negotiate`).
    - **Season 2 dogfooding & offseason fixes (`feat/season2-dogfood`):** `game_squad_register` and
      `game_squad_numbers_set` self-navigation from any screen via `SelectSubtabEvent` plus clean
      disabled-Confirm handling ([#120](https://github.com/27mfp/fm-scoutr/issues/120)),
      `game_player_search` virtualised `playertable` scrolling pagination (40+ unique rows per
      query, [#121](https://github.com/27mfp/fm-scoutr/issues/121)), `game_tactics_set` mentality /
      instruction updates without requiring `formation` ([#123](https://github.com/27mfp/fm-scoutr/issues/123)),
      `game_inbox_open_action` `GenericDropdown` (`SelectionField`) support in `ActionBar` with
      optional `choice` ([#124](https://github.com/27mfp/fm-scoutr/issues/124)), `game_advance`
      exclusion of `ClubVisionNegotiationCard` from `game_meeting` ([#125](https://github.com/27mfp/fm-scoutr/issues/125)),
      and `game_meeting` badge deduplication inside `StandardButton`.
    - **Offseason & gap-closure wave (`feat/fix-season2-gaps`, closing #121, #122, #125, #126, #127, #130):**
      `game_club_vision_negotiate` (2-stage `ClubVisionNegotiationCard` vision/5-year-plan + season
      expectations negotiation), `game_season_expectations_set` (inbox `Expectativas da Época`
      per-competition radios + live budget preview), `game_squad_bonuses_set` (inbox
      `CollectiveWinBonusBlocks` league/cups/continental tiers), `game_save` native `FMMenuDropdown`
      row 0 save + disk mtime verification, `game_player_search` combinable position/age/wage/grade
      filters over virtualised scroll pagination, and `game_standings_read` look-ahead past
      `LeagueFateShortText`/`LeagueFateCompetitionShortText` qualification/relegation badges (`18/18`
      rows).
    - **Scope decision ([ADR 0014](adr/0014-simulate-matches-defer-live-match-ui.md)):** matches
      are simulated via `game_match_play` (instant result), and further live match-engine UI
      controls are intentionally deferred until explicitly requested.

24. **Done — Standalone desktop career & save management (`fm-app` + `fm_mcp::engine`).** The
    desktop window (`fm-scoutr`) embeds the live-game and save-management engine directly
    in-process without requiring an MCP client or stdio transport. The eighth tab (**Manage**,
    `Alt+8`, plus sidebar **Manage Game**) exposes the registered actions in domain groups
    and searchable **All Actions**. The app builds forms from the tool schemas, previews
    writes before applying them and displays structured results. **Settings → Live Game
    Bridge** includes bridge configuration, diagnostics and the plugin installer. See the
    [desktop guide](app.md#manage-the-live-game).

25. **Done — Desktop Wave 2 (dashboard, fixtures, tactical solver, notes & workflow polish).**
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

26. **Done — Desktop performance and regression coverage.** Player view preparation runs on
    workers. The app caches palette matches and thumbnails, filters fixtures by club before
    building display rows, and uses an exact assignment solver for Best XI. Synthetic
    benchmarks and invariant tests are in the [verification guide](verification.md#the-window-without-a-display).

27. **Done — Modern and legacy MCP over stdio.** The server implements `2026-07-28` with
    per-request metadata and fog-of-war arguments, and keeps the `2025-06-18` handshake and
    session fog-of-war tool. Binary-level tests exercise both revisions. See the [MCP guide](mcp.md).

28. **Done — Desktop write previews and incoming offers.** Apply matches the current form's
    preview. The app keeps pending actions visible until they finish. An incoming offer that
    blocks Advance opens directly from Home or Manage by its inbox message ID. The
    [career smoke test](../tools/live/README.md#career-smoke-test) exercises the offer and
    verifies the experiment save.

29. **Done — Plugin release companion.** The [packaging command](install.md#packaging-the-plugin-for-a-release)
    builds a ZIP with the DLL and Steam build ID for installation alongside the Rust binaries.

## Open work

The [live capability checklist](progress.md) records partial actions and their live evidence.
International participation restrictions still need a confirmed write during a friendly
call-up window. The [match scope decision](adr/0014-simulate-matches-defer-live-match-ui.md)
keeps instant result as the default for career runs.

The save patch writer handles fixed-width player fields (abilities, attributes, condition,
sharpness, value, height, reputations, feet) and fixed-width contract/loan fields (`contract.wage`,
`contract.start`, `contract.end`, `contract.squad_status`, `loan.end` — live-verified in FM27 on
2026-12-09). Variable-length and structural save edits (names, adding/removing contract clauses,
scheduling future transfers, or moving players between clubs) remain open.
