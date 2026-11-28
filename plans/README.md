# Implementation plans

Quick `improve` audit of `a5a6ec8`, 2026-11-22. The maintainer selected all three findings. Rust 1.99.0 and Cargo are pinned. The workspace contains the save reader and writer (`fm-core`), CLI (`fm-cli`), SQLite catalog (`fm-store`), and GPUI desktop app (`fm-app`).

| Order | Plan | Priority | Effort | Fix risk | Confidence | Depends on | Status |
|---|---|---|---|---|---|---|---|
| 001 | [Publish patches after verification](001-publish-verified-patches.md) | P1 | M | Medium | High | None | DONE (`dde81df`, 303 tests, CLI build and Clippy verified) |
| 002 | [Publish backups only after validation](002-publish-validated-backups.md) | P1 | M | Medium | High | 001 for shared dependency and lockfile edits | DONE (`f0e4902`, backup tests and integrated checks verified) |
| 003 | [Refresh catalog tabs after import](003-refresh-catalog-after-import.md) | P2 | S | Low | High | None | DONE (`bb66314`, 136 tests and app build verified) |
| 004 | [Wave 1: close the gap with live editors](004-wave-1.md) | P1 | L | Medium | High | None | DONE (branch `wave-1`, 541 tests, real-save patch/undo verified) |
| 005 | [Wave 2: editing, bulk edits and presets](005-wave-2.md) | P1 | L | Medium | High | 004 | DONE (branch `wave-2`, 571 tests, real-save bulk/undo verified) |

Run 003 independently. If 001 and 002 land in the same workspace, finish 001 first so 002 can reuse its `tempfile` dependency. This is an integration order. The backup behavior has no runtime dependency on the patch behavior.

## Audit scope

Reviewed the save write paths, backup and restore, catalog import completion, and their existing tests and CI gates. The quick pass excluded an exhaustive review of all 32 table decoders, dependency advisories, release packaging, performance benchmarks, and testing inside Football Manager.

## Findings considered and rejected

- Imported tables being served directly from the save in the Tables pane is intentional. `start_tables` documents that path. The refresh finding applies to the catalog-backed Clubs and Staff views.
- Restore tolerating an unreadable in-game date is a documented policy in `backup::restore`. The backup plan preserves that policy and the career check.
- Replacing the vendored `xattr` workaround is outside this pass. `docs/DESIGN.md` records the Linux compatibility issue that motivated it.

## Verification baseline

`cargo test --offline --locked --workspace --release --quiet` passed all 432 tests at `a5a6ec8`. The implementation plans carry the relevant locked CI commands as acceptance gates.

## Integrated implementation

The local branch `t3/atomic-backup-publish` in `/home/miguel/.t3/worktrees/fm-scout/t3-6239f960-79b86ddde9ce7fda` contains plan 001 (`ada665e`), plan 003 (`a4acf82`), and plan 002 (`f0e4902`). At `f0e4902`, `cargo test --locked --workspace` passed all 447 tests. The locked CLI and GUI builds, Clippy for the headless crates, and `git diff --check a5a6ec8..HEAD` passed. Clippy reported existing warnings.
