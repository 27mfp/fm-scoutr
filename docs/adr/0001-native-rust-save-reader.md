---
status: accepted
---

# Native Rust save reader, with `fmsave` as the differential reference

## Context

The previous app took five to six minutes per save before new data appeared, while its SQLite
queries were already fast (0.01–1.4 s). The wait was entirely ingest. Measured on one save:
decompressing all 80 sections takes 0.54 s in Rust and 0.56 s in Python, but `fmsave export` of
all 32 tables took 265 s as 32 processes and 39.5 s as one process sharing the section cache. The
file is cheap; decoding and formatting the records is not.

## Decision

Write the readers in Rust from the container up, and port tables in tiers. Keep `fmsave` as the
reference the output is compared against field by field (`tools/harness/differential.py`,
`tools/harness/differential_tables.py`), and generate the layouts from its data rather than
transcribing byte offsets by hand. Do not embed Python or shell out to its CLI: that keeps the
decode cost, which is the whole problem.

## Consequences

- The binary needs no Python, no game install and no scripting runtime; `cargo test` runs the whole
  suite with no save on disk.
- Every new table arrives with a differential check, and a half-finished decoder reads as partial
  coverage (`--only-fields`) rather than as a pass.
- The CLI must be honest about what is missing: ported and pending tables are listed separately
  (`IMPLEMENTED`, `NOT_PORTED`), so an unported table never shows up as an empty one.
- Two artefacts stay outside the repository's tests — the `fmsave` virtualenv and the real saves —
  so field-by-field verification on a new machine is opt-in, documented in `docs/developing.md`.
