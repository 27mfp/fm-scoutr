# Architecture decisions

One decision per file, in the form Context → Decision → Consequences. A decision that is later
reversed keeps its number and gains `status: superseded by NNNN`; it is never edited to look right
in hindsight.

`docs/design.md` holds the measurements that motivated these decisions. When the two disagree, the
ADR is the decision and `design.md` is the evidence.

| # | Decision | Status |
|---|---|---|
| [0001](0001-native-rust-save-reader.md) | Native Rust save reader, with `fmsave` as the differential reference | accepted |
| [0002](0002-gpui-desktop-window.md) | GPUI and `gpui-component` for the desktop window | accepted |
| [0003](0003-open-unregistered-builds-on-a-borrowed-layout.md) | Open unregistered builds on a borrowed layout | accepted |
| [0004](0004-clock-from-the-save-summary.md) | The displayed clock comes from the save summary, not `game_info` | accepted |
| [0005](0005-vendor-and-patch-xattr.md) | Vendor and patch `xattr` instead of moving off `gpui` | accepted |
| [0006](0006-save-first-game-second-clicks-last.md) | Answer from the save first, the game second, and clicks last | accepted |
| [0007](0007-generic-bridge-protocol.md) | The bridge protocol is generic `{"id", "op", ...}` | accepted |
| [0008](0008-run-in-game-calls-on-the-game-thread.md) | Every call into the game runs on the game's own thread | accepted |
| [0009](0009-desktop-input-through-a-virtual-pointer.md) | Desktop input goes through a virtual pointer from a separate driver | accepted |
| [0010](0010-probe-every-save-location.md) | Probe every save location, with an override | accepted |
| [0011](0011-thin-bridge-logic-in-rust.md) | The plugin is a thin bridge of primitives; the logic lives in Rust | accepted |
| [0012](0012-locate-game-controls-by-identity.md) | Find game controls by identity, never by display text | accepted |
| [0013](0013-labels-through-the-games-string-table.md) | Game flows match labels through the game's string table, not one language | accepted |
| [0014](0014-simulate-matches-defer-live-match-ui.md) | Simulate matches by default and defer live match-engine UI controls | accepted |
| [0015](0015-chat-through-the-users-own-agent-over-acp.md) | The Chat runs the user's own agent over ACP, with Scoutr's tools under a host policy | accepted |
