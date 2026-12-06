# Architecture

One page: the stack, the rules for choosing a backend, and the failure modes that shaped it. The
diagram is the MCP stack; the window and the CLI sit on the same readers, and the table below
places them.

```
                        ┌───────────────────────────┐
   MCP client / agent ──│ fm-mcp                    │
        (stdio,         │ JSON-RPC 2.0, one per line│
     one JSON object    └─────────────┬─────────────┘
      per line)                       │
                                      │  chooses a backend per tool
              ┌───────────────────────┼────────────────────────┐
              │                       │                        │
              ▼                       ▼                        ▼
   ┌────────────────────┐  ┌──────────────────────┐  ┌──────────────────────┐
   │ fm-core save reader│  │ game bridge (TCP)    │  │ desktop fallback     │
   │                    │  │ 127.0.0.1:27127      │  │ linux_ui.py          │
   │ opens .fm directly │  │ one JSON object/line │  │ grim, hyprctl, wtype │
   │ no game required   │  │ {"id","op",...}      │  │ vptr virtual pointer │
   └────────────────────┘  └──────────┬───────────┘  └──────────┬───────────┘
                                      │                         │
                                      ▼                         ▼
                         ┌────────────────────────┐   ┌──────────────────────┐
                         │ BepInEx 6 C# plugin    │   │ Hyprland / Wayland   │
                         │ inside the game        │   │ window, not game state│
                         │ game thread, no DLL    │   └──────────────────────┘
                         └────────────────────────┘
```

## Components

| Piece | Where | Role |
|---|---|---|
| Desktop window | `crates/fm-app` | GPUI window over the save readers, SQLite catalog and `fm_mcp::engine` live bridge; manages careers directly without an MCP client; the `fm-scoutr` binary |
| Command line | `crates/fm-cli` | the same readers and writer from a terminal; the `fm` binary |
| Catalog | `crates/fm-store` | SQLite snapshots, row hashes, name search and comparison |
| MCP server | `crates/fm-mcp` | stdio JSON-RPC in `lib.rs`; the tool registry and schemas in `tools/`; one folder per backend: `save/` (save reader), `game/` (game bridge and the flows composed on it), `desktop.rs` (desktop fallback) |
| Save reader | `crates/fm-core` | container, metadata, tables and players straight from a `.fm` file |
| Game bridge client | `crates/fm-mcp/src/game/bridge.rs` | TCP client; `FM_BRIDGE_ADDR`, default `127.0.0.1:27127` |
| Game bridge host | BepInEx 6 plugin (C#) | runs inside the game's managed runtime, on the game's own thread |
| Desktop driver | `desktop/linux_ui.py`, `desktop/vptr.c` | screenshot, click, key and type on the Linux desktop |
| API map | `docs/game/API-MAP.md` | managed members, names and offsets, resolved from IL2CPP metadata |
| Inbox plan | `docs/game/INBOX-PLAN.md` | what the inbox exposes in-process, and what is native-only |

## Boundary rules

1. **Read from the save when the save has it.** Squad, ability, contracts, fixtures and stored
   tactics come from `fm-core`. This needs no running game, no injection and no thread, and it is
   the only backend whose answers are reproducible.
2. **Ask the game when the save does not have it.** Live objects, the UI tree, the inbox
   collection, actions and anything the game resolves from its own data files (competition names,
   for example) go through the bridge. The save is a snapshot; the bridge is the session.
3. **Never click when a bridge call exists.** `desktop_*` is a fallback for what has no operation
   yet, not an alternative path to the same action. A click depends on window position, layout and
   focus, and it produces no structured answer; a bridge call does.

Tool names carry the backend as prefix: `save_*` reads the save, `game_*` goes through the game bridge,
`desktop_*` is the desktop fallback, and `server_status` spans them.

Every tool answers in one shape (`crates/fm-mcp/src/reply.rs`): the payload in `structuredContent`,
the same JSON as a text block, and an `outputSchema` in `tools/list`. A failure sets `isError` and
carries `{"error": {code, message, next_step, backend, retryable}}`; `code` is a closed set and
`next_step` names the tool or argument to try next. Arguments are checked against the tool's
`inputSchema` before any backend runs, and an unknown tool is JSON-RPC `-32602`.

The bridge protocol is deliberately generic: a request is `{"id", "op", ...}`, a reply is
`{"id", "ok", "result"}` or `{"id", "ok", "error"}`. Adding an op must not require a change to the
Rust client, and `id` exists so a late reply can never be mistaken for another call's.

## Failure modes already hit

**`winmm.dll` is the crack's loader.** The game directory's small forwarder-only `winmm.dll` is not
a free injection slot: its import table pulls `artifact.dll` by ordinal, and loading it is the DRM
bypass. Replacing it with an equivalent proxy removes the bypass and the game stops at "The server
is not reachable". The working proxy slot was `version.dll`; BepInEx removes the need for both.

**IL2CPP from a foreign thread breaks session loads.** A payload that calls `il2cpp_thread_attach`
and walks the runtime from its own thread hangs inside IL2CPP and can stop the game loading a save.
A bare thread with no IL2CPP work does not, so the problem is the foreign call, not the presence of
code. Consequence: every call into the game must run on the game's thread. The BepInEx plugin is
already inside that runtime; the old window-message hook was an attempt to borrow the thread from
outside and did not survive nontrivial calls.

**The game defaults to cloud saves.** A save the player thinks is current may be under
`cloud/games`, inside the Proton prefix (`compatdata/<appid>/pfx/.../AppData/Local/...`), not under
the local `games/` folder. Reading only `games/` finds stale files or nothing. `FM_SCOUTR_SAVES`
exists to point the search somewhere explicit when the heuristics are wrong.

**Clicks race the physical cursor.** Hyprland's dispatchers move the shared cursor and then press
the button, so a hand on the mouse can land the press elsewhere. This looked like "small widgets do
not register". The fix is `vptr`: a virtual pointer is a separate device, so the physical cursor
never moves and the two cannot interfere. Keyboard input already went through a separate virtual
device, which is why typing worked while clicks did not.

## Configuration

Every variable this workspace reads, with its default, is in
[`developing.md`](developing.md#environment-variables). The two that change which backend answers
are `FM_SCOUTR_SAVES` (the save search) and `FM_BRIDGE_ADDR` (the bridge address).
