---
status: accepted
---

# Desktop input goes through a virtual pointer from a separate driver process

## Context

Hyprland's dispatchers move the shared cursor and then press the button, so a hand on the physical
mouse can land the press elsewhere. This looked like "small widgets do not register" and made clicks
unreliable exactly where they mattered.

## Decision

Click through `vptr`, a separate virtual input device, driven by `linux_ui.py` in its own process.
The driver needs the session's environment, which the stdio server does not have.

## Consequences

- The physical cursor never moves, and the two input paths cannot interfere.
- The driver stays out of `fm-mcp`; the server points at it with `FM_UI_DRIVER` and runs it with
  `FM_UI_PYTHON`.
- Keyboard input already worked this way, which is why typing was reliable while clicking was not.
