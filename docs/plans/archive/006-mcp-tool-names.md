# 006: MCP tool names and goal-level tools (proposal)

Status: implemented on 2026-11-30. 34 tools under the `save_*`, `game_*`, `desktop_*` prefixes plus
`server_status`. Decided: no aliases for the old names (an old name is an unknown tool); the five
stubs and `game_bridge_ping` are gone; `inbox_list` merged into `game_inbox_list`. Goal-level tools
are deferred to the lineup pilot (ADR 0011). `TOOLS` in `crates/fm-mcp/src/tools/mod.rs` is the
live list; the text below is the proposal as written.

Source of truth for the inventory: `TOOLS` in `crates/fm-mcp/src/tools/mod.rs`. Vocabulary from
`GLOSSARY.md` ("The agent surface"); boundary rules from `docs/architecture.md` and
[ADR 0006](../../adr/0006-save-first-game-second-clicks-last.md); ops are generic per
[ADR 0007](../../adr/0007-generic-bridge-protocol.md).

## 0. The real count

**41 registry entries, not 41 working tools: 36 are wired and 5 are stubs.** The registry test
(`every_advertised_tool_has_a_registry_entry_and_a_schema`) pins schemas = `TOOLS`, so `tools/list`
returns all 41.

| Backend | Total | Wired | Stub |
|---|---|---|---|
| save reader | 7 | 7 | 0 |
| game bridge | 28 | 23 | 5 (`transfer_offer_make`, `transfer_offer_respond`, `contract_renew`, `inbox_reply`, `match_play`) |
| desktop fallback | 5 | 5 | 0 |
| diagnostic (several) | 1 | 1 | 0 |

Also: `inbox_list` (wired) and `game_inbox` (wired) are near-duplicates, so the distinct wired
surface is smaller still.

## 1. Inventory and proposed names

Bridge-op column is the op sent (not renamed; ADR 0007 keeps ops generic and separate from tool names).

| Current name | Backend | What it does | State | Proposed name | Notes |
|---|---|---|---|---|---|
| `fm_status` | diagnostic (save reader + config) | Server build, which backends are configured, saves found | wired | `server_status` | Rename; cross-backend, so no backend prefix. Should also report bridge reachability, which absorbs `game_bridge_ping` |
| `fm_continue` | game bridge (`continue_game`) | Press Continue `times` times, stop at next event or match day | wired | `game_continue` | Rename |
| `fm_load_career` | game bridge (`load_last_save`) | Load the menu's most recent career | wired | `game_load_career` | Rename; composed by goal tool `career_open` |
| `fm_save` | game bridge (`save_game`) | Dispatch the game's own Save; the file is written after the reply | wired | `game_save` | Rename; NOT `save_*` (that prefix means "reads the .fm file"); composed by `career_save` |
| `game_launch` | game bridge + Steam process | Start FM through Steam, wait for the bridge | wired | `game_launch` | Keep. Touches the host (Steam) and the bridge; prefix is by what it ends up answering from |
| `game_state` | game bridge (`game_state`) | Phase, flow state, open panels, no action | wired | `game_state` | Keep |
| `game_bridge_ping` | game bridge (`ping`) | Ping the plugin | wired | (drop) | Merge into `server_status` / `game_state` (an unreachable bridge already errors with the next step) |
| `game_ui_dump` | game bridge (`dump_ui`) | UI tree as JSON | wired | `game_ui_tree` | Rename; matches the `read_tree` primitive |
| `game_reference_fields` | game bridge (`reference_fields`) | Property names of an `FM.UI` reference type | wired | `game_debug_reference_fields` | Rename; `game_debug_*` marks discovery tools |
| `game_events` | game bridge (`event_log_*`) | start/read/stop the passive event log | wired | `game_event_log` | Rename; singular noun |
| `game_club_values` | game bridge (`club_values`) | Read named club properties live | wired | `game_club_values` | Keep |
| `game_inbox` | game bridge (`inbox_list`) | Inbox rows, optional detail and sender | wired | `game_inbox_list` | Rename; absorbs `inbox_list` filters |
| `inbox_list` | game bridge (`inbox_list`, filtered in Rust) | Same op filtered by `unread`/`limit`; refuses `category`; schema says ids "inbox_reply takes" | wired | (drop) | Merge: add `unread` and `limit` to `game_inbox_list` |
| `game_inbox_message` | game bridge (`inbox_list` + `inbox_fields`) | One message in full (joins two ops in Rust) | wired | `game_inbox_read` | Rename |
| `game_inbox_options` | game bridge (`inbox_options`) | Offered responses of a news message | wired | `game_inbox_options` | Keep |
| `game_inbox_respond` | game bridge (`inbox_respond`) | Dispatch an offered silent response; destructive | wired | `game_inbox_respond` | Keep; composed by `inbox_answer` |
| `game_inbox_fields` | game bridge (`inbox_fields`) | All properties of the first message | wired | `game_debug_inbox_fields` | Rename |
| `inbox_reply` | game bridge (none) | Free-text reply | stub | (drop) | Covered by `game_inbox_respond`; stub message already says so |
| `game_open_panel` | game bridge (`open_tab`) | Open a PanelID screen, or list loaded panels | wired | `game_open_panel` | Keep |
| `quick_pick` | game bridge (`quick_pick`) | Fire the game's own quick-pick on the bound tactic | wired | `game_quick_pick` | Rename |
| `lineup_read` | game bridge (`lineup_read`) | Pitch slots, identities, counts of the bound tactic | wired | `game_lineup_read` | Rename; needs the tactics screen bound |
| `lineup_set` | game bridge (`lineup_set`) | Put one player into one slot; reply is the dispatch | wired | `game_lineup_set` | Rename; the name `lineup_set` is reused by the goal tool in section 3 |
| `game_people` | game bridge (`squad_read`) | Persons the open screens have bound, with identities | wired | `game_people` | Keep |
| `tactics_set` | game bridge (`tactics_set`) | Change one of 3 tactic slots | wired | `game_tactics_set` | Rename |
| `board_requests` | game bridge (`board_requests`) | Live board requests | wired | `game_board_requests` | Rename |
| `transfer_offer_make` | game bridge (none) | Bid for a player | stub | `game_transfer_offer_make` | Rename if kept; see open question 3 |
| `transfer_offer_respond` | game bridge (none) | Accept/reject/counter an offer | stub | `game_transfer_offer_respond` | Same |
| `contract_renew` | game bridge (none) | Renew a contract | stub | `game_contract_renew` | Same |
| `match_play` | game bridge (none) | Play next match, instant or highlights | stub | `game_match_play` | Same; overlaps `game_continue` with `stop_on_match_day` |
| `saves_list` | save reader | Saves on this machine, newest first, with build and date | wired | `save_list` | Rename |
| `squad_list` | save reader | Players of one squad with UIDs | wired | `save_squad_list` | Rename |
| `squad_analyze` | save reader | Depth/ability/contract/development summary | wired | `save_squad_analyze` | Rename |
| `tactics_get` | save reader | Stored tactics and lineup per slot | wired | `save_tactics_get` | Rename; stale versus live, hence the explicit `save_` |
| `next_match` | save reader | Next two fixtures | wired | `save_next_match` | Rename |
| `finances_get` | save reader | Monthly finances by section | wired | `save_finances_get` | Rename |
| `transfers_search` | save reader | Players the club could sign, filtered | wired | `save_transfers_search` | Rename |
| `window_list` | desktop fallback | Compositor windows | wired | `desktop_window_list` | Rename |
| `screen_capture` | desktop fallback | PNG of the game window | wired | `desktop_capture` | Rename |
| `screen_click` | desktop fallback | Click in window pixels | wired | `desktop_click` | Rename |
| `screen_key` | desktop fallback | Press a key | wired | `desktop_key` | Rename |
| `screen_type` | desktop fallback | Type text | wired | `desktop_type` | Rename |

Result if all accepted: 41 -> 38 entries (drop `game_bridge_ping`, `inbox_list`, `inbox_reply`),
plus the goal-level tools below. The glossary's "Desktop fallback" entry names `screen_*` and
`desktop/linux_ui.py`; it would be updated to `desktop_*`.

## 2. Naming rules applied

- **Prefix = the backend that answers**: `save_*` reads the `.fm` file only; `game_*` goes through the
  game bridge; `desktop_*` is the desktop fallback. The prefix tells an agent how fresh and how
  reproducible the answer is (ADR 0006).
- **`<backend>_<noun>[_<noun>]_<verb>`**, verb last, from a small set: `list`, `read`, `get`, `set`,
  `respond`, `open`. No `fm_` prefix: it names the product, not a backend.
- **No prefix = goal-level tool** (section 3), named `<domain>_<verb>`; it composes backend tools,
  and the reply says what it confirmed. A goal-level name may equal a retired primitive name
  only when it is a strict superset (see `lineup_set`).
- **`game_debug_*`** marks discovery tools that exist to find bridge fields, not to answer user goals.
- Edge cases: `game_launch` also starts a Steam process (prefixed by what it leaves running);
  `game_save` writes through the game, so it is `game_`, not `save_`; `server_status` is the only
  tool about the server itself and spans backends, so it has no backend prefix; `game_inbox_read`
  joins two bridge ops inside Rust, still a single backend.

## 3. Proposed goal-level tools

All of them need Rust, not the plugin, to choose actions, validate and read back (matches the pending
thin-bridge ADR). Each is read-back confirmed; an unconfirmed result is an error that states the
next step.

| Tool | Inputs | Composes | Confirms by |
|---|---|---|---|
| `career_open` | `launch` (default true), `timeout_s` | `game_state` -> (`game_launch` if bridge down) -> `game_load_career` when phase is `main_menu` -> poll `game_state` | `game_state.phase == in_game`; error names the phase it got stuck in. This is today's `tools/live/cold-start.sh` as one tool |
| `career_save` | `timeout_s` | `game_save` -> poll `save_list` | A save whose mtime is after the call, with no `error` from `save_list`; returns its path, so `save_*` tools can read the newest file. Fixes "the reply is the dispatch, not the bytes" |
| `lineup_get` | none | `game_state`; `game_open_panel FullScreenTeamSelection` when the tactic is not bound; `game_lineup_read` | `pitch.verified`, `filled/total` from the read itself |
| `lineup_set` | `player` (name or person identity), `slot` (TeamSelectionIndex) | As `lineup_get`; resolve a name to an identity with `game_people`; `game_lineup_set`; `game_lineup_read` | The read-back slot holds the identity, else error. Input is a superset of today's `lineup_set`, so no alias is needed for this one |
| `lineup_quick_pick` | none | As `lineup_get`; `game_quick_pick`; `game_lineup_read` | `filled == total` on the read-back, with the changed slots listed |
| `inbox_answer` | `index`, `option_index` or `option` label, `accept_confirmation` | `game_inbox_options` (validate the option is silent and in range) -> `game_inbox_respond` -> `game_inbox_list` | The message is no longer answerable or its options changed. Confirmation rule is the weakest here; needs a check of what the list shows after a reply before building |

Not proposed: `tactics_set` as a goal tool. The only live read of tactics is the bound screen, and
`save_tactics_get` is stale until `career_save` runs, so confirmation would need a save round trip.
Revisit once the plugin exposes a live tactics read. Transfers and contracts have no bridge op yet.

## 4. Rename impact

Bridge op names stay as they are (ADR 0007), so the plugin's op dispatch in `plugin/Bridge/TcpBridge.cs` does
not change. Plugin files below mention tool names only in comments/docs and need a read-through, because
several op names are identical to old tool names (`lineup_set`, `inbox_list`, `quick_pick`) and must
not be renamed by a blind find-replace.

| File | What changes |
|---|---|
| `crates/fm-mcp/src/tools/mod.rs` | `TOOLS` names and titles; `call()` match arms; drop entries; alias map if kept |
| `crates/fm-mcp/src/tools/schema.rs` | Tool names, plus cross-references in descriptions (`lineup_read`, `game_inbox`, `inbox_list`, `inbox_reply`, `squad_list`, `transfers_search`, `game_open_panel`, `game_state`) |
| `crates/fm-mcp/src/tools/stubs.rs` | `not_wired` arms and messages naming `inbox_reply`, `game_inbox_respond`, `game_inbox` |
| `crates/fm-mcp/src/tools/bridge.rs` | Doc comments and error text (`saves_list`, `lineup_read`, `game_inbox_fields`, `game_state`, `game_launch`...) |
| `crates/fm-mcp/src/tools/screen.rs` | `describe("window_list" / "screen_*")` labels |
| `crates/fm-mcp/src/tools/{saves,squad,game,transfers,status}.rs` | Module docs |
| `crates/fm-mcp/src/game/bridge.rs`, `crates/fm-mcp/src/save/club.rs` | Comments and error strings (`ask for game_inbox first`) |
| `crates/fm-mcp/src/tests.rs` | Calls to `game_inbox_respond`, `inbox_list`, `game_inbox_options`, `fm_status`, `lineup_set`, `game_events`, `contract_renew`, `screen_*`, `quick_pick`, `lineup_read`, `inbox_reply`, `game_launch`, `game_inbox_fields`, `fm_save`, `window_list` |
| `tools/live/cold-start.sh`, `tools/live/README.md` | `game_launch`, `game_state`, `fm_load_career`, `game_open_panel`, `lineup_read`; the script could collapse into `career_open` |
| `docs/game/README.md`, `docs/game/API-MAP.md`, `docs/roadmap.md` | Tool name lists (many) |
| `plugin/README.md` | Wired-surface list (`lineup_*`, `inbox_list`, `quick_pick`, `game_state`, `tactics_set`, `game_people`, `game_open_panel`, `game_launch`, `board_requests`, `saves_list`, `fm_load_career`, `fm_continue`) |
| `plugin/{SaveGame,LoadCareer,GameState,LineupPick,QuickPick,OpenTab,Inbox,EventLog,SquadRead,ReferenceFields}.cs` | Comments only; check each, op names stay |
| `GLOSSARY.md` ("Desktop fallback"), `AGENTS.md` if it lists tools | `screen_*` -> `desktop_*` |
| User-side MCP permission allowlists (outside the repo) | Per-tool entries such as `mcp__<server>__fm_status` break on rename |

No match, no change: `plugin/tests/`, `.github/`, `.claude/settings.local.json`, `tools/live/mcp-call.sh`.
`saves_list` hits in `crates/fm-app/` are an unrelated Rust identifier (the window's own list), not the tool.

## 5. Open questions

1. **Final names.** Confirm or change: `server_status`, `game_ui_tree`, `game_debug_*`, `game_event_log`,
   `game_inbox_read`, and the `save_*_get`/`_list` verbs. Goal-level `career_*` versus `game_*`.
2. **Aliases for old names.** Recommendation: hidden, short-lived aliases handled in `call()` only,
   not listed in `tools/list`. Reasons: two entries per tool doubles the schema payload the agent reads
   on every session and invites it to pick the old one; a client that cached `tools/list` or a script
   (`cold-start.sh`) still works for one release; the result text prefixes "renamed to X" so the
   agent self-corrects. Delete after the scripts and docs move. This pays for itself only if
   something outside this repo calls the old names; if the user is the only caller, skip aliases and
   rename in one commit. The existing registry test would need a case for the alias map.
3. **Stubs.** Keep the 4 unwired game tools (`transfer_offer_*`, `contract_renew`, `match_play`) in
   `tools/list`? Recommendation: hide them until wired. The registry's "stays advertised" design aids
   discoverability, but every listed stub costs schema tokens and a failed call.
4. **Primitives versus goal tools.** Once goal-level tools exist, keep `game_lineup_set` etc. in
   `tools/list`, or hide them behind a flag (debug) so the agent sees one way to do each thing?
5. **`inbox_answer` and `tactics_set`.** Build now with the weaker confirmation, or wait for a live
   read that can confirm?
