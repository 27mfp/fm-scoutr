---
status: accepted
---

# Every call into the game runs on the game's own thread

## Context

A payload that called `il2cpp_thread_attach` and walked the runtime from its own thread hung inside
IL2CPP and could stop a save loading; a bare thread with no IL2CPP work did not. The old
window-message hook tried to borrow the game's thread from outside and did not survive nontrivial
calls. The `winmm.dll` in some game folders is the DRM loader, not a free injection slot.

## Decision

Run in-process on the game thread through a BepInEx 6 plugin, and abandon the window-message and
foreign-thread approaches.

## Consequences

- The bridge is a plugin inside the game's managed runtime; nothing in Scoutr injects, proxies a DLL
  or borrows a thread from outside.
- Work is queued from `Update` and budgeted, because the game thread cannot block.
- The plugin's channel and job lifecycle is part of the protocol's cost (see ADR 0007).
