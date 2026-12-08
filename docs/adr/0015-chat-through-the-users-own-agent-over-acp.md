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
  and JetBrains) has adapters for Claude Code, Codex and Gemini CLI. `session/new` takes the MCP
  servers the agent should use, permission requests come back to the client, and login stays with
  each CLI, so a ChatGPT, Claude or Gemini subscription is used the way its vendor supports.

## Decision

The first Chat is an ACP client. The window starts a chat agent (presets for Claude, Codex and
Gemini; the command is the user's to change) in an empty folder the Chat owns, and gives it one MCP
server: the same `fm-scoutr` executable run as `fm-scoutr mcp`, under an `fm_mcp::Policy`:

- the fog of war is pinned to the window's preference; per-call `fog_of_war` and
  `server_fog_of_war_set` cannot change it, and with the fog on the raw-row reads
  (`save_table_read`, `save_catalog_table_read`, `save_catalog_compare`) are hidden;
- unless the user allows writes, only read-only tools are listed or run. Write tools are hidden
  rather than kept for previews, because a native preview can stage changes in an open game panel.

The client is written by hand over `serde_json` and std threads, like `fm-mcp`'s own JSON-RPC,
rather than with the tokio-based ACP SDK: the subset is small and the window's dependency pair is
pinned (ADR 0002). Each prompt carries a context block (save, managed club, date, view, selection,
fog of war, language).

## Consequences

- No credentials, OAuth or billing in Scoutr. A login the agent reports (`-32000`) is shown as "log in
  with that CLI", not implemented.
- Users without Node or one of the CLIs get no Chat until a second provider exists. A built-in
  provider (Sign in with ChatGPT or an API key over the Responses API, calling the tool registry
  in-process) remains open and would reuse the same policy and context.
- Chat agents are coding agents with their own file and shell tools. The empty working directory
  and the absence of fs and terminal capabilities limit what reaches the user's files, but the
  agent's own settings still govern its built-in tools.
- The policy binds only the server the Chat hands over, registered as `scoutr-chat`. An agent that
  also has the unrestricted `fm-scoutr` server in its own settings can call that copy too, so the
  Chat must check what the agent loaded and warn, or ask the user to remove that registration.
