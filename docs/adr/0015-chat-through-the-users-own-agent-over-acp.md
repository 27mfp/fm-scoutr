---
status: accepted
date: 2026-12-08
---

# 0015: The Chat runs the user's own agent over ACP, with Scoutr's tools under a host policy

## Context

Users want to ask questions about their career (who to sign, how to train, which tactic suits the
squad) from inside the window, with the save as context. `fm-mcp` already answers those questions
for any MCP client, so the open choice is who runs the model and who pays for it:

- **A login to a model provider inside Scoutr.** OpenAI's Sign in with ChatGPT lets open-source,
  locally run apps spend the user's ChatGPT plan through the Responses API, with OAuth, PKCE and a
  loopback callback. Scoutr would have to run the whole agent loop itself (stream, call tools,
  resend history), and the plan-usage path is a preview: `store: false`, `stream: true`, function
  tools only, no hosted MCP. Remote or paid apps need OpenAI's approval.
- **API keys or an OpenAI-compatible endpoint.** Stable and provider-neutral, but the user pays per
  token and Scoutr still owns the agent loop.
- **The agent the user already has.** The Agent Client Protocol (ACP, JSON-RPC over stdio, by Zed
  and JetBrains) has adapters for Claude Code and Codex, and Google's Antigravity CLI (`agy acp`) speaks it itself. `session/new` takes the MCP
  servers the agent should use, permission requests come back to the client, and login stays with
  each CLI, so a ChatGPT, Claude or Gemini subscription is used the way its vendor supports.

## Decision

The first Chat is an ACP client. The window starts a chat agent (presets for Claude, Codex and
Gemini through `agy`; the command is the user's to change) in an empty folder the Chat owns, and gives it one MCP
server: the same `fm-scoutr` executable run as `fm-scoutr mcp`, under an `fm_mcp::Policy`:

- the fog of war is pinned to the window's preference; per-call `fog_of_war` and
  `server_fog_of_war_set` cannot change it, and with the fog on the raw-row reads
  (`save_table_read`, `save_catalog_table_read`, `save_catalog_compare`) are hidden;
- unless the user allows writes, only read-only tools are listed or run. Write tools are hidden
  rather than kept for previews, because a native preview can stage changes in an open game panel.

The agent is kept to that server's tools in two layers:

- **The client refuses every other tool.** A permission request for a tool that is not
  `scoutr-chat`'s is answered with a refusal without asking the user, and shown as blocked. This
  covers every agent's requests; the instructions the agent gets are a hint, not a fence.
- **The client stops a foreign call that runs without asking.** An agent may run what it judges
  harmless with no request at all: Codex in `read-only` ran `ls /` that way. When a call that is
  not Scoutr's shows as running or finished, the client cancels the turn and shows the call as
  blocked. What it already read cannot be taken back, so this backs the preset fences up rather
  than replacing them. For `agy`, which reports a call running before its hook decides on it, the
  client waits for the call to finish, so a hook refusal is not cut short by a cancelled turn.
- **Each preset switches off what its adapter lets a client switch off.** Claude
  (`claude-agent-acp`) gets `_meta.claudeCode.options.tools: []`, which removes its built-in tools,
  `strictMcpConfig`, which hides the MCP servers the user added to Claude, and `allowedTools` for Scoutr's read-only tools only, and switches to the `default` mode, so a
  write still asks the user even when their settings start Claude in `auto`. Codex
  (`codex-acp`) starts in its `read-only` mode with `CODEX_CONFIG` switching off its shell, web
  search, sub-agent, image and ChatGPT-apps features, and every MCP server the user added to
  Codex (listed by name with `codex-acp cli mcp list --json`): in `read-only` Codex runs an MCP
  tool without asking, and the trace showed it reaching for the user's `node_repl` to run `ls`. `agy acp` starts with `--sandbox`
  and takes no tool options over ACP; with `toolPermission: "always-proceed"` in the user's
  settings it runs every tool without a request. It does run the `PreToolUse` hooks of
  `<cwd>/.agents/hooks.json` first, whatever those settings say, so the Chat writes one into its
  own working directory that runs `fm-scoutr acp-gate scoutr-chat`: Scoutr's read-only tools are
  allowed, its writes answer `force_ask` (which `agy` turns into an ACP permission request), and
  every other tool is denied before it runs. A smoke with the client's stop turned off showed the
  hook alone denying `read_file`, `run_command` and `search_web`.

The message types come from `agent-client-protocol-schema` (serde only, pinned exactly). The
transport, request bookkeeping and threads are written by hand over std threads, like `fm-mcp`'s
own JSON-RPC, rather than with the tokio-based ACP SDK, whose runtime the window does not have and
whose GPUI pairing is pinned (ADR 0002). The session's rules (fog of war, read-only, language) go
as `session/new`'s `systemPrompt` when the agent offers it and with the first prompt otherwise;
every prompt carries a context block (save, managed club, date, view, selection).

## Consequences

- No credentials, OAuth or billing in Scoutr. A login the agent reports (`-32000`) is shown as "log in
  with that CLI", not implemented.
- The vendors' terms (checked 2026-12-08) shape what the Chat may do with a subscription.
  Anthropic forbids third-party apps that offer Claude.ai login, route requests through a user's
  plan on their behalf, or handle its credentials; it allows a user signing in to Claude Code
  with their own plan, and whether an app starting the user's own `claude-agent-acp` falls under
  that has changed more than once in 2026. Google's Antigravity terms allow wrapping `agy` in a
  third-party interface over ACP and forbid using its OAuth tokens outside it. OpenAI says nothing
  either way about `codex-acp`. So Scoutr never reads, stores or passes any agent's credentials,
  never offers a login of its own, never starts an agent with a permission bypass, identifies
  itself in `clientInfo`, and offers an API key for Claude as the path the terms clearly allow.
- Users without Node or one of the CLIs get no Chat until a second provider exists. A built-in
  provider (Sign in with ChatGPT or an API key over the Responses API, calling the tool registry
  in-process) remains open and would reuse the same policy and context.
- Chat agents are coding agents with their own file and shell tools. Claude's are removed from the
  client, Codex's through its feature flags, and `agy`'s are denied by the Chat's hook. The hook
  is a file in the working directory: if `agy` stops reading it, or the gate cannot start, its
  tools run unasked again and only the client's stop remains. A foreign read that runs
  without asking is stopped only after it ran, so a fence that removes the tool is the one that
  prevents it; the empty working directory and the absence of fs and terminal capabilities limit
  what such a call reaches.
- The policy binds only the server the Chat hands over, registered as `scoutr-chat`. An agent that
  also has the unrestricted `fm-scoutr` server in its own settings can call that copy too, so the
  Chat must check what the agent loaded and warn, or ask the user to remove that registration.
