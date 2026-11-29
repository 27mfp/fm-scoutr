---
status: accepted
---

# Open unregistered builds on a borrowed layout

## Context

Every save on the author's machine is build `27.0.0+2493426`, which `fmsave` has no layout for; it
borrows `27.0.0+2486695` by section schema. Refusing to open such a save would make the tool
useless on the saves its author actually has, and guessing silently would make every number
suspect.

## Decision

Open an unregistered build by borrowing the nearest registered layout, chosen by the section
schema of the section being decoded rather than by the build string. Report per table whatever
differs from the registry, and refuse to write until the caller acknowledges the borrowed layout.

## Consequences

- Nothing is guessed at silently: `fm info`, `fm tables` and the window all say the layout is
  borrowed, and a write needs `--allow-borrowed-layout` (or the window's acknowledgement).
- The registry stays honest — an unregistered build is not silently promoted to registered.
- A section-schema mismatch is the signal to look at, not the build number.
