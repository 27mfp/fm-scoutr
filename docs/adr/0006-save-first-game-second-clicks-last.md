---
status: accepted
---

# Answer from the save first, the game second, and clicks last

## Context

Three backends can answer a tool call, and only one is deterministic: the save reader needs no game,
no injection and no thread. The bridge answers live state the save does not hold. A click depends on
window position, layout and focus, and returns nothing structured.

## Decision

Read from the save when the save has it; use the bridge for live state the save lacks; treat
`screen_*` as a fallback for what has no bridge op, never as an alternative path to an existing one.

## Consequences

- Most answers are reproducible and testable without the game.
- The desktop driver remains a last resort, and adding a bridge op retires the click that stood in
  for it.
- A tool that could be answered from the save but is answered by a click is a defect, not a
  shortcut.
