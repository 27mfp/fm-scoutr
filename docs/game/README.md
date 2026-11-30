# The live game

The control surface for Football Manager 27. It reads what the save already knows, asks the running
game for what the save does not, and falls back to the Linux desktop only when neither can answer.

## Stack

```
MCP client ──stdio──> fm-mcp ──> fm-core      (save files)
                              ├─> game bridge (TCP, BepInEx 6 plugin in the game)
                              └─> linux_ui.py (screenshots and clicks, fallback)
```

The server is `crates/fm-mcp`, a Rust MCP server over stdio: JSON-RPC 2.0, one object per line,
stdout reserved for protocol traffic and diagnostics on stderr.

```sh
cargo run -p fm-mcp
```

It exposes squad and fixture reads, the transfer search, finances, save discovery, the game
bridge, and the desktop fallback. The tool schemas in `crates/fm-mcp/src/lib.rs` are the contract a client reads.

## Save files

`fm-core` opens a save directly and decodes its container, metadata and tables. No game install,
scripting runtime or injected code is involved. The MCP tools that use it are `save_list`,
`save_squad_list`, `save_squad_analyze`, `save_tactics_read` and `save_next_match`.

Saves are searched under `Sports Interactive/Football Manager <n>` in the local `games/` folder and
in the Steam cloud folder `cloud/games/`. A Proton install keeps both inside its prefix, one per
Steam app id, so the search also walks `compatdata/*/pfx/drive_c/users/*/Documents` and the
`AppData/Local` cloud location. The game defaults to cloud saves, so `cloud/games` is usually the
one that is current.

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
request is op-specific. The client in `crates/fm-mcp/src/bridge.rs` is generic: a new op needs no
change on the Rust side. Today it exposes `ping` (no MCP tool of its own; `server_status` and
`game_state` cover it), `dump_ui` (`game_ui_tree`), `reference_fields` (`game_debug_reference_fields`, the property-vocabulary
discovery instrument), `club_values` (`game_club_values`, named live values of the club), the
inbox reader (`game_inbox_list`, `game_inbox_read`, `game_inbox_options`, `game_inbox_respond`,
`game_debug_inbox_fields`), `continue_game` (`game_continue`, the game's own Continue button)
and `board_requests` (`game_board_requests`, the club's live board requests). `tactics_set` (`game_tactics_set`) writes formation and
mentality onto the live tactic, verified by the game's own read-back; `game_open_panel` opens a
loaded game screen (e.g. `FullScreenTeamSelection`) through the game's own tab event;
`quick_pick` (`game_quick_pick`) sends the screen's own quick-pick event with the bound team tactic and reports the
dispatch, which `lineup_read` (`game_lineup_read`) then verifies; `lineup_set` (`game_lineup_set`) puts a person into a slot by its
`TeamSelectionIndex` with the slot dropdown's own pick event, and `game_people` lists the persons
the open screens have bound. `game_launch` starts the game and waits for the bridge, and
`game_state` (`main_menu`, `in_game`, `not_ready`, plus the open panels) is the poll between
launch, load and screens. `lineup_read` reports the players in the tactics screen's pitch
records under `pitch` and keeps the bound tactic's property-channel results at the top level.
Each source reports a null filled count when occupancy is unknown. `save_game` (`game_save`)
is the game's own save; `event_log_start`,
`event_log_read` and `event_log_stop` are one MCP surface (`game_event_log`) that starts, drains and
stops the passive observer of every event the game dispatches.

The listener will be hosted by a BepInEx 6 C# plugin running inside the game. That placement is the
point: the plugin already lives in the game's managed runtime, so it runs requests on the game's
own thread instead of calling IL2CPP from a foreign one, and it needs no proxy DLL or crack slot.

`FM_BRIDGE_ADDR` points the client at another address:

```sh
FM_BRIDGE_ADDR=127.0.0.1:27128 cargo run -p fm-mcp
```

## Desktop fallback

`linux_ui.py` is the sensor and hand of last resort on this Hyprland desktop: it lists windows,
captures one with `grim`, clicks, presses keys and types with `wtype`. Point `FM_UI_DRIVER` at it
when it is not in the checkout, and `FM_UI_PYTHON` at the interpreter.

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

### Isolated desktop for live tests

Run live tests in a dedicated nested Hyprland session. On this host, `~/.config/hypr/fm-agent.lua`
places the nested compositor's `aquamarine` window on `fm-agent`. Its three settings keep the
session usable in the background.

Exercise lineup operations through MCP and verify the result with structured game data from the
bridge. An action's dispatch only confirms it was sent. Use a second MCP read to confirm the
affected slots.

- `workspace = "name:fm-agent silent"` on a workspace that belongs to the second monitor, so the
  game never opens on a workspace in use and the host's view does not switch when it starts.
- `render_unfocused = true`, because a compositor whose window is not visible stops producing
  frames. Without it `grim` against the nested socket blocks forever waiting for a frame.
- `no_initial_focus = true` keeps focus on the user's current window when the compositor starts.

1. Use `hyprctl instances` to identify the nested Wayland socket and instance signature. Use the
   nested compositor's Xwayland display for Steam. Confirm that the parent `aquamarine` window is
   on `fm-agent` before launching Steam in the nested session. A Steam client already running on
   the host can reuse the host display, so verify game placement independently.
2. Run `fm-mcp` and direct desktop driver calls with the nested `DISPLAY`, `WAYLAND_DISPLAY`
   and `HYPRLAND_INSTANCE_SIGNATURE`. Launch the test game with `FM_BRIDGE_PORT=27128` and set
   `FM_BRIDGE_ADDR=127.0.0.1:27128` on the MCP server.
3. Before using `desktop_*` or calling a live game action, confirm that `desktop_window_list` finds Football
   Manager under the nested instance and that `game_state` reaches its test bridge. Use
   `desktop_capture`, `vptr` and `wtype` through the nested socket. If isolation is unavailable,
   pause the live test and continue any checks that can run without the game.

To start a new nested instance, run `Hyprland -c <test-config>` from the host Wayland
session with the host's `WAYLAND_DISPLAY` and unset `DISPLAY` and
`HYPRLAND_INSTANCE_SIGNATURE` in the launcher. Use a separate config with Xwayland enabled.
An `exec-once` command in that config can write the three new display variables to a private
session file for later MCP invocations.

Focus inside the nested session is asked for twice — `hyprctl dispatch focuswindow address:…`
(what a plain `.conf` nested session answers) and `hyprctl eval 'hl.dispatch(hl.dsp.focus(…))'`
(what a Lua-config session answers); each refuses the other's form, and `linux_ui.py` sends both.
Keyboard input uses `wtype` on the nested session's Wayland socket.

## Reference

- `API-MAP.md` — the managed API of the build, resolved by name from the IL2CPP metadata.
- `INBOX-PLAN.md` — how the inbox is reachable in-process, and what is native-only.
- `injection-spike.md` — the retired DLL injection, VM image tooling, UnityFS reader and OCR probe
  (the code is in git history before this move).

## Licence

Scoutr is MIT (`LICENSE` at the repository root). `wlr-virtual-pointer-unstable-v1.xml` and the
`vptr-protocol.*` files generated from it come from the wlr-protocols project, MIT, copyright ©
2019 Josef Gajdusek; their copyright and permission notice is retained in the XML and generated
files.
