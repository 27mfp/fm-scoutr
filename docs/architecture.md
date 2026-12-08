# Architecture

The MCP server and the desktop app's **Manage** view share the tool registry, validation,
write guard and backends. The CLI and the save-browsing views use the save reader and catalog
directly.

```mermaid
flowchart LR
    MCP["MCP client"] -->|stdio| Server["fm-mcp"]
    Server --> Engine["Tool registry and action engine"]
    Manage["Scoutr Manage"] -->|in-process| Engine
    Chat["Scoutr Chat"] -->|ACP over stdio| ChatAgent["Chat agent: Claude, Codex, Gemini"]
    ChatAgent -->|"stdio, fm-scoutr mcp (host policy)"| Server
    Engine --> Save["fm-core save reader"]
    Engine -->|TCP 127.0.0.1:27127| Agent["FmAgent in Football Manager 27"]
    Engine --> Desktop["linux_ui.py desktop fallback"]
    Desktop --> Hyprland["Hyprland session"]
```

## Components

| Piece | Where | Role |
|---|---|---|
| Desktop window | `crates/fm-app` | GPUI window over the save reader, SQLite catalog and `fm_mcp::engine`. `fm-scoutr` runs live actions in-process. |
| Command line | `crates/fm-cli` | the same readers and writer from a terminal; the `fm` binary |
| Catalog | `crates/fm-store` | SQLite snapshots, row hashes, name search and comparison |
| Chat | `crates/fm-app/src/chat` | ACP client that starts the user's chat agent and hands it `fm-scoutr mcp` under a host policy (ADR 0015) |
| MCP server | `crates/fm-mcp` | Stdio JSON-RPC in `lib.rs`, the shared desktop API in `engine.rs`, the tool registry and schemas in `tools/`, and the implementations in `save/`, `game/` and `desktop.rs` |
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

Tool prefixes identify the backend. `game_*` goes through the game bridge, `save_*` uses the
save reader, and `desktop_*` uses the desktop fallback. `server_status` checks all three.

The shared dispatch validates the input schema, enforces fog of war, and applies the write guard
before running the handler. Legacy MCP clients set fog of war for the session. Modern MCP clients
pass it with each relevant call. The app supplies its saved preference to the shared engine.

MCP tool results carry `structuredContent`, the same JSON as a text block, and `isError`.
`tools/list` includes the input and output schemas. The app consumes the Rust result directly.
See the [MCP guide](mcp.md) for request examples and error fields.

The bridge protocol is deliberately generic: a request is `{"id", "op", ...}`, a reply is
`{"id", "ok", "result"}` or `{"id", "ok", "error"}`. Adding an op must not require a change to the
Rust client, and `id` exists so a late reply can never be mistaken for another call's.

## Failure modes already hit

**IL2CPP from a foreign thread breaks session loads.** A payload that calls `il2cpp_thread_attach`
and walks the runtime from its own thread hangs inside IL2CPP and can stop the game loading a save.
A bare thread with no IL2CPP work does not, so the problem is the foreign call, not the presence of
code. Consequence: every call into the game must run on the game's thread. The BepInEx plugin is
already inside that runtime; the old window-message hook was an attempt to borrow the thread from
outside and did not survive nontrivial calls.

**The game defaults to cloud saves.** A save the player thinks is current may be under
`cloud/games`, inside a Proton prefix (standard or Flatpak Steam under
`compatdata/<appid>/pfx/.../AppData/Local/...`), or on native Windows under
`$USERPROFILE/Documents` / `OneDrive/Documents` and `AppData/Local`, not under the local `games/`
folder. Reading only `games/` finds stale files or nothing. `FM_SCOUTR_SAVES` exists to point the
search somewhere explicit when the heuristics are wrong.

**Clicks race the physical cursor.** Hyprland's dispatchers move the shared cursor and then press
the button, so a hand on the mouse can land the press elsewhere. This looked like "small widgets do
not register". The fix is `vptr`: a virtual pointer is a separate device, so the physical cursor
never moves and the two cannot interfere. Keyboard input already went through a separate virtual
device, which is why typing worked while clicks did not.

## Configuration

Set `FM_SCOUTR_SAVES` to replace the save search, `FM_BRIDGE_ADDR` to change the bridge client
address, and `FM_UI_DRIVER` to choose a desktop driver path. See the
[environment reference](developing.md#environment-variables).
