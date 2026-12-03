# Live test helpers

Run these only against the isolated test game (see
[`docs/game/README.md`](../../docs/game/README.md#isolated-desktop-for-live-tests)).

- `experiment-session.py` opens an experiment save on the nested desktop, runs the probe command,
  and restores the last-saved preferences and any requested language or plugin override on exit.
  Use it for live action proofs.
- `isolated-session.sh` starts the nested Hyprland and Steam inside it, with the BepInEx override
  and the test bridge port, and records the session's variables for the scripts below.
- `mcp-call.sh TOOL [JSON]` calls one `fm-mcp` tool and prints its text. It sources the isolated
  session's variables from `FM_LIVE_ENV`, uses `target/debug/fm-mcp` unless `FM_MCP` names another
  binary, and stops after `FMCALL_TIMEOUT` seconds (90).
- `cold-start.sh --games DIRECTORY --preferences DIRECTORY SAVE` runs the experiment launcher
  and checks that the team-selection panel and lineup can be read. Use `--plugin` to test a
  candidate build.
- `bridge.py '{"op":…}'` sends one request straight to the bridge (127.0.0.1:27128), for ops the
  MCP server does not expose.
