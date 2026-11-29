---
status: accepted
---

# The displayed clock comes from the save summary, not `game_info`

## Context

`game_info` carries a date, but it can retain the previous simulation day. Using it alone put four
of the eight saves on the author's machine one day out, which makes "newer than its snapshot" and
every displayed date wrong.

## Decision

Read the displayed date and the time slot from `save_game_summary`'s structured clock. Keep
`game_info`'s own date as a second, unshown fact.

## Consequences

- Displayed dates agree with the game, including after a late-night save.
- **In-game date** and **file write time** stay independent facts; neither substitutes for the
  other when deciding whether a snapshot is stale.
- A save whose summary clock is missing falls back to `game_info`, and says so rather than
  pretending the two agree.
