# Architecture

The MCP server, the desktop app's **Manage** view and the CLI's `fm tool` share the tool
registry, validation, write guard and backends. The rest of the CLI and the save-browsing views
use the save reader and catalog directly.

```mermaid
flowchart LR
    MCP["MCP client"] -->|stdio| Server["fm-mcp"]
    Server --> Engine["Tool registry and action engine"]
    Manage["Scoutr Manage"] -->|in-process| Engine
    Chat["Scoutr Chat"] -->|ACP over stdio| ChatAgent["Chat agent: Claude, Codex, Gemini"]
    ChatAgent -->|"stdio, fm-scoutr mcp (host policy)"| Server
    Cli["fm tool"] -->|in-process| Engine
    Engine --> Save["fm-core save reader"]
    Engine -->|TCP 127.0.0.1:27127| Agent["FmAgent in Football Manager 27"]
    Engine --> Desktop["linux_ui.py desktop fallback"]
    Desktop --> Hyprland["Hyprland session"]
```

## Components

| Piece | Where | Role |
|---|---|---|
| Desktop window | `crates/fm-app` | GPUI window over the save reader, SQLite catalog and `fm_mcp::engine`. `fm-scoutr` runs live actions in-process. |
| Command line | `crates/fm-cli` | the same readers and writer from a terminal, and every MCP tool through `fm_mcp::engine` (`fm tool`); the `fm` binary |
| Catalog | `crates/fm-store` | SQLite snapshots, row hashes, name search and comparison |
| Chat | `crates/fm-app/src/chat` | ACP client that starts the user's chat agent and hands it `fm-scoutr mcp [--read-only] [--proposals] [--fog on\|off]` as its only MCP server, `scoutr-chat`, under a host policy; `acp.rs` is the transport, `guard.rs` and `hook.rs` the fence, `thread.rs` the conversation (ADR 0015) |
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

### The Chat's boundary

The window does not run a model. `fm-app` starts the user's own chat agent (Claude, Codex, or
Gemini through `agy acp --sandbox`, or a custom ACP command) as a child process in an empty folder
it owns and speaks ACP to it over stdio. The agent, in turn, starts `fm-scoutr mcp ...` (the same
executable, dispatched by `serve_if_asked` before any window opens) as its MCP server, handed over
in `session/new`. Nothing else is reachable from the agent: it has no file system or terminal
capability from the client and no other MCP server.

- **The Chat is a client of the registry, never a second backend.** Every answer comes from the
  same tools and backends as an MCP client's; the window adds no read path for the agent.
- **The host policy decides what the agent sees, not the agent's instructions.** The fog of war is
  pinned to the window's preference, and unless the user allows writes only read-only tools and
  `chat_propose` are listed. The instructions the agent gets are a hint.
- **The agent never writes.** It proposes through `chat_propose`; the window opens the Manage
  form, and the change goes through the preview, write gate and confirmation of any other
  write. No path from the agent reaches a save or the game without the user.
- **The window keeps the fence two ways.** The client refuses every tool that is not `scoutr-chat`'s
  and stops a foreign call that runs without asking. Each preset also removes or locks the agent's
  own tools at startup (Claude options, Codex `read-only` and `CODEX_CONFIG`, an `agy`
  `PreToolUse` hook that runs `fm-scoutr acp-gate scoutr-chat`). A custom agent has only the
  first.
- **Credentials stay with the agent's CLI.** Scoutr reads, stores and passes none.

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
