---
status: accepted
---

# The bridge protocol is generic `{"id", "op", ...}`

## Context

New game operations arrive faster than the Rust client should be rebuilt, and replies can arrive
after the caller has moved on. A typed request enum would make every new op a coordinated change on
both sides.

## Decision

A request is `{"id", "op", ...}`; a reply is `{"id", "ok", "result"}` or `{"id", "ok", "error"}`.
The client does not enumerate ops. `id` is mandatory on both sides.

## Consequences

- Adding an op needs no change to the Rust client, and an unknown op fails at the plugin with a
  named error rather than at compile time.
- A late reply can never be mistaken for another call's.
- The plugin owns the op names; the client's documentation of them is descriptive, not normative.
