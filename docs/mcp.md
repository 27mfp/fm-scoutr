# MCP server

`fm-mcp` is Scoutr's MCP server. Configure your client to launch the executable with no
arguments over stdio. For installation, Claude Code registration and the live FM27 plugin,
see the [installation guide](install.md). The desktop app uses the same action engine
in-process through **Manage**. See the [desktop guide](app.md#manage-the-live-game).

## Backends and tool discovery

| Tool family | Use it for | Prerequisite |
|---|---|---|
| `save_*` | Save discovery, squad and staff analysis, fixtures, finance, tables, catalog snapshots, backups and fixed-width patches | A local `.fm` save for direct reads. Catalog queries use committed snapshots in a caller-supplied catalog. |
| `game_*` | Live game state, inbox, tactics, recruitment, training, match day and career actions | FM27 with the FmAgent plugin. Run `game_state` to check the phase and what is open. |
| `desktop_*` | Window list, screenshot and input on the game window | The [Hyprland desktop driver](game/README.md#desktop-fallback). |

Call `server_status` to check backend availability and save discovery. Find tool names,
parameters and result schemas through `tools/list`. For game coverage and gaps, see the
[live capability checklist](progress.md). For backend selection, see the
[architecture](architecture.md#boundary-rules).

## Stdio protocol

Send one UTF-8 JSON-RPC 2.0 object per line. Each request with an ID gets a single response
line. Use integer or string IDs. The server ignores notifications and writes diagnostics to
stderr. The game's separate TCP bridge uses its own [request format](game/README.md#game-bridge).

### MCP 2026-07-28

Send the metadata below under `params._meta` on each request. The client capability object can
be empty. `server/discover` reports the supported versions, tool capability and instructions.
A client can also start with `tools/list` or `tools/call` and the same metadata.

```sh
fm-mcp <<'JSONL'
{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
JSONL
```

Modern results carry `resultType: "complete"` and server info under `result._meta`.
Discovery and the tool list also carry `ttlMs: 300000` and `cacheScope: "public"`.
The tool list returns a single page.

### MCP 2025-06-18

Start with `initialize`. The reply includes `protocolVersion`, `serverInfo`, capabilities and
instructions. Subsequent requests use the same process with ordinary JSON-RPC parameters.

```sh
fm-mcp <<'JSONL'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke-test","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
JSONL
```

### Tool calls and errors

Pass the tool name as `params.name` and its arguments as an object in `params.arguments`.
On modern requests include `params._meta` alongside them. The server validates arguments
against `inputSchema` before dispatch. Results include `structuredContent`, the same JSON
serialized as a text block in `content`, and `isError`.

When `isError` is true, `structuredContent.error` carries `code`, `message`, `next_step`,
`backend`, `retryable` and optional `details`. Protocol faults use the JSON-RPC `error` object.
An unknown tool uses `-32602`. A modern request naming an unsupported protocol version uses
`-32022` and lists the supported versions.

## Fog of war

Ask the user which information to use before analysing their career. With fog on, use game
reads for the manager's knowledge, including attribute ranges. With fog off, the analysis can
also use full save data.

- **Modern clients** pass `fog_of_war: "on"` or `"off"` in the arguments of tools that
  advertise it. The choice applies to that call.
- **Legacy clients** call `server_fog_of_war_set` with
  `{"mode":"on","apply":true}` or `{"mode":"off","apply":true}` in the same server process.
  This sets the session's mode.

The full-truth squad, staff and recruitment tools require fog off. The save reads for
tactics, finances and facilities can read the managed club with fog on by omitting `club`.
For a fog-on analysis, avoid generic save table and catalog reads that expose hidden data.
Those tools return saved fields directly. See the [analysis skill](../skills/fm-scoutr-analysis/SKILL.md).

### Host policy

A host that spawns the server for someone else's model can limit it with `fm_mcp::Policy`
(`serve_with`). The window's Chat starts `fm-scoutr mcp [--read-only] [--proposals] [--fog on|off]`
([ADR 0015](adr/0015-chat-through-the-users-own-agent-over-acp.md)):

- `--fog` pins the fog of war. `fog_of_war` disappears from the tool schemas, a value passed
  anyway is replaced by the pinned one, and `server_fog_of_war_set` is hidden. With `--fog on`
  the raw-row reads (`save_table_read`, `save_catalog_table_read`, `save_catalog_compare`) are
  hidden too.
- `--read-only` lists and runs only read-only tools. A write tool returns a
  `precondition_failed` error rather than a preview.
- `--proposals` lists `chat_propose`, a read-only tool that records a write tool's name, arguments
  and a summary for the user to review in the window. It validates the arguments against that
  tool's schema and changes nothing.

The server instructions gain a note for each limit, and `server_status` reports the pinned fog
of war. The plain `fm-mcp` binary runs with no policy.

## Review an incoming offer

A blocked `game_advance` result can identify an incoming offer through `blocker.tool:
"game_trade_offer"`. Call `game_trade_offer` with `action: "read"` and `message_id` set to
`blocker.id`. The ID resolves to the current inbox row even after newer messages shift its
index. The app supplies it through **Review offer**. Keep the same ID when previewing and
applying a response.

## Preview and apply

1. Read the current value with the matching tool, then preview the proposed action with
   `apply: false` (the default). Some previews return the arguments alone. Others open
   a game panel to read or stage a draft. Match substitutions and tactical changes can
   leave a pending draft in the match screen. Check the panel before continuing the match.
2. After agreement, repeat the call with `apply: true`. For batch writes that return
   `planned_count`, pass it back as `expect` to reject a changed count.
3. Read the result back through the appropriate save or game tool.

For example, the following **legacy** tool call previews a tactic change and returns the
planned arguments. It can run with the game closed:

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"game_tactics_set","arguments":{"formation":"4-3-3","mentality":"attacking","apply":false}}}
```

Live bridge writes generally require a known `game_state.is_live_match` of `false`.
Match-day, career lifecycle and low-level UI operations have exemptions. Read modes of
tools that can both read and write still return current state with `apply` omitted.
