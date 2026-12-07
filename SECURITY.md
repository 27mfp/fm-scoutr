# Security

## Reporting a vulnerability

Please report a vulnerability privately, through GitHub's **Report a vulnerability** button on the
repository's Security tab, not in a public issue. Expect an answer within a week.

## What runs where

- Save browsing, catalog operations and the `fm` CLI operate on local files. The app keeps
  its catalog and backups under the XDG data directory by default.
- The app's live tools and `fm-mcp` both connect to the plugin at `127.0.0.1:27127` by default.
  `FM_BRIDGE_ADDR` overrides the client address. The app also exposes an address setting.
  MCP itself runs over stdio. Bridge setup can download the pinned BepInEx archive from
  GitHub, or install it from a supplied ZIP.
- The FmAgent plugin, inside the game, listens on `127.0.0.1` only and serves one client at a time.
  Any process that can reach that loopback listener can send requests without authentication.
  Keep the port local.
- Save patches write verified copies. Backup restore replaces the selected save after
  checking the career and date and keeping a copy of the previous file. See
  [save compatibility and writes](README.md#save-compatibility-and-writes).
