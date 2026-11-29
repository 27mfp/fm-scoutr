---
status: accepted
---

# Probe every save location, with an override

## Context

The game defaults to Steam Cloud, so saves may live under `cloud/games` inside a Proton prefix
rather than under `Documents/.../games`. Reading only one folder finds stale files or nothing, and
the location differs per Steam library, prefix and install type.

## Decision

Probe every native install, Wine/Proton prefix and Documents redirect, and let `FM_SCOUTR_SAVES`
replace the search outright. Do not write a Steam app id into the search path.

## Consequences

- "It finds nothing" is answerable from the logs and from the documented roots.
- A user with an unusual layout points at it once instead of fighting the heuristics.
- The search order is shared by the app and both harnesses through `tools/harness/save_search.py`, so the
  app and the differential runs see the same saves.
