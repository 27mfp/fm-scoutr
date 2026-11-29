---
status: accepted
---

# GPUI and `gpui-component` for the desktop window

## Context

The product requirement was a data-dense table over tens of thousands of players: virtualized
rows, sortable columns, filters and a profile drawer. Rune had the better renderer and a headless
verification story, but at `0.0.1` with no releases and no virtualized data table — choosing it
meant writing that component first. `gpui-component` ships a virtualized `Table` and `Input` on
crates.io.

## Decision

Build the window on `gpui 0.2.2` with `gpui-component 0.5.1`. Do not upgrade `gpui-component` to
0.10: that line resolves `gpui-pre 0.3.12` and cannot compile alongside `gpui 0.2.2`.

## Consequences

- The window's tests mount a real (`test-support`) gpui window with no display behind it, so CI
  can run them headlessly.
- The stack is pinned; an upgrade is a coordinated move of both crates, not a version bump.
- This pin is what drags in the `xattr` build failure recorded in ADR 0005.
