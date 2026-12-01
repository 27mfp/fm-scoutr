# Security

## Reporting a vulnerability

Please report a vulnerability privately, through GitHub's **Report a vulnerability** button on the
repository's Security tab, not in a public issue. Expect an answer within a week.

## What runs where

- `fm-scoutr` and `fm` read and write local files only: saves, a SQLite catalog under
  `$XDG_DATA_HOME/fm-scoutr/`, backups and settings. They open no network connections.
- `fm-mcp` is an MCP server over stdio. Its `game_*` tools connect to the plugin's bridge on
  `127.0.0.1` (port 27127 by default, `FM_BRIDGE_ADDR` overrides it).
- The FmAgent plugin, inside the game, listens on `127.0.0.1` only and serves one client at a time.
  The bridge has **no authentication**: any process running as your user on the same machine can
  drive the game through it, the same as it could drive the game's window. Do not forward the
  port to another machine.
- Writes to a save always go to a new file, verified and journaled; the source save is never edited
  in place (see the README's "What it never does").
