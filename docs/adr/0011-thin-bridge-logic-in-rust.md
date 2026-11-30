---
status: accepted
---

# The plugin is a thin bridge; the logic lives in Rust

## Context

Every game feature so far has been a bridge op written in C#: `lineup_set` parses a person's
identity, derives the `PlayerIndex`, chooses the action (`ptvl` 2), builds the `qvJ6` bag with
`plyr`, `pIdy` and `TSix`, and sends `EventFmxTeamSelectionPickPlayer`. Changing any of those
decisions means a plugin rebuild, a reinstall into the game folder and a game restart, and none of
it can be unit-tested outside the game. The plugin has grown to about 9,400 lines, more than half
in `Inbox.cs`. ADR 0008 requires only that calls into the game run on the game thread. It does not
require that the decisions about those calls be made there.

## Decision

The plugin keeps only the **bridge primitives**: operations that must touch the game's managed
runtime on its own thread and that carry no football meaning of their own.

- `send_event(event_id, reference, payload)`: dispatch a game event.
- `read_tree(path, limits)`: read a bounded part of the bindings tree.
- `build_record(...)`, `build_person(...)`: build a `Record`, `DynamicReference` or
  `PersonReference` from generic JSON (keys, typed values, nesting).
- `open_panel`, `game_state`, `save`.

Everything else moves to Rust in `fm-mcp`:

- Parse identities and derive the `PlayerIndex`.
- Choose the action and the record keys (`ptvl`, `qvJ6`, `pIdy`, `TSix`, …).
- Validate arguments before anything reaches the game.
- Confirm every write by a **read-back** through `read_tree`.
- Return errors that name the next step.

## Consequences

- A new game feature is mostly Rust and tests. The plugin is rebuilt only when a new primitive is
  needed, which should be rare.
- The meaning of the game's FourCC keys and event ids lives in one place, in Rust, beside the tests
  that pin it, instead of in C# constants and `plugin/README.md` prose.
- A feature now takes several bridge round trips, for example build, send and read back, where one
  op used to do all three. The extra latency is accepted. Composition must not hold game objects
  across calls except by the references the primitives return, and identities are good only for
  the game session that read them.
- The existing composite ops (`lineup_set`, `quick_pick`, `inbox_*`, `load_last_save`,
  `continue_game`, `tactics_set`, …) are legacy. They stay until their logic has moved, one feature
  at a time, starting with `lineup_set` and `quick_pick`.
- This narrows ADR 0007 without reversing it. The protocol stays generic `{"id", "op", ...}`, but
  the op set is small, stable and documented, rather than growing with every feature.
