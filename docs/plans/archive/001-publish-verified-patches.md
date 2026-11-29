# Plan 001 — Publish patches after verification

> Run each verification gate in order and update plan 001 in `docs/plans/README.md` when done. Before editing, run `git diff --stat a5a6ec8..HEAD -- crates/fm-core/Cargo.toml Cargo.lock crates/fm-core/src/rewrite.rs crates/fm-core/src/rewrite/tests.rs crates/fm-cli/src/patch.rs`. Compare the excerpts below if the implementation has drifted.

- Priority P1 · Effort M · Fix risk medium · Confidence high
- Category correctness and data integrity · Dependencies none
- Planned at `a5a6ec8` on 2026-11-22

## Why this matters

A failed `fm patch` can leave its output published or replace an existing output under `--force`. The CLI verifies the allowed byte ranges and reads back the requested values after `rewrite_with` has already renamed the candidate. The writer also uses a shared staging filename and checks destination existence before the write. Two independent writes can interfere and publication can overwrite an output that appeared after the check. README promises a verified copy and explicit consent to overwrite.

## Current state

- `crates/fm-core/src/rewrite.rs:176–221` checks `self.out.exists()`, writes the candidate from `writing_path(self.out)`, opens it with `Container::open`, and calls `fs::rename(&writing, self.out)`. `write` calls `File::create(writing)` at line 296, flushes and syncs it, and applies the source permissions near line 342.
- `crates/fm-cli/src/patch.rs:214–229` calls `rewrite::rewrite_with(save, out, …, existing)` then `verify_edited(save, out, &ranges)?` and `reread(out, sets)?`. `verify_edited` delegates to `rewrite::verify`. `reread` uses `Container`, `SaveInfo`, and `GameDb` to check the requested values.
- `rewrite` and `rewrite_with` are public core entry points. Keep their signatures and basic structural validation. Extend the API for callers that require pre-publication checks. Follow the existing `Result` propagation and typed `Existing` policy.
- `crates/fm-core/src/rewrite/tests.rs:163` provides a small synthetic save. The refusal, force and permissions tests start near lines 409, 427, 447, and 476. CLI tests currently exercise argument parsing. `Cargo.lock` already resolves `tempfile` 3.27.0 transitively.

## Scope and workflow

Edit `crates/fm-core/Cargo.toml`, `Cargo.lock`, `crates/fm-core/src/rewrite.rs`, `crates/fm-core/src/rewrite/tests.rs`, and `crates/fm-cli/src/patch.rs`. Keep the save format, editable fields, verification algorithm, backup behavior and UI outside this change. Use branch `advisor/001-publish-verified-patches` if implementing independently. Use imperative commit subjects, consistent with `Reuse the core JSON string encoder in the CLI`. Push or open a PR only on operator request.

## Steps

1. Add `tempfile = "3.27"` to `fm-core` and update the lockfile offline with `cargo check --offline -p fm-core`. Verify exit 0 and confirm the lockfile diff adds the dependency edge to the existing version. In `Rewrite::run`, create a uniquely owned staging file in the output directory. Pass its already-open file to `write`; use file-handle metadata and permissions for the staging file. Keep the structural reopen, flush, source permissions, and file sync before publication. Remove the fixed staging path and let the owned temporary file clean up on errors. Publish with `persist_noclobber` under `Existing::Refuse` and `persist` under `Existing::Replace`. Keep useful refusal diagnostics, including the existing source/output guard. `cargo test --locked -p fm-core rewrite::tests` must pass. Update the cleanup test to check for leftover files independent of staging filenames.
2. Add a checked rewrite entry point accepting a one-shot callback over the candidate path after `Container::open` and before publication. Have `rewrite_with` delegate with an empty check. Wire CLI `patch` to run both `verify_edited` and `reread` in the callback. Preserve their diagnostic context and the success summary. Capture the phase durations where each phase runs so rewrite time excludes the checks. `cargo test --locked -p fm-cli patch::tests` must pass.
3. Extend `rewrite/tests.rs` with focused tests around the publication boundary. Have a synthetic validator reject a structurally valid candidate and assert no output or staging file remains. Repeat with `Existing::Replace` and assert the previous output bytes survive. Assert the validator sees a readable candidate and the final output still has its original state while the callback runs. In refusal mode arrange for the destination to appear during the callback and assert publication reports a refusal and preserves its bytes. Tests should use `Scratch` and the existing fixture, with no real save required. `cargo test --locked -p fm-core rewrite::tests` must pass with the new cases included.

## Done criteria

- `cargo test --locked -p fm-core -p fm-store -p fm-cli`, `cargo build --locked --bins -p fm-cli`, and `cargo clippy --locked --all-targets -p fm-core -p fm-store -p fm-cli` exit 0. CI permits existing Clippy warnings.
- Rejected candidates leave the final output untouched and staging cleaned up. Successful publication retains source permission coverage. The new no-clobber test passes deterministically.
- `git diff --check` exits 0 and the final diff is confined to the listed scope and the plan status row.

## Stop conditions and maintenance

Stop on incompatible drift, verification still failing after two focused attempts, a requirement to change the save format, or a required dependency update beyond the existing `tempfile` resolution. At review, trace every validation failure to cleanup before publication. Future semantic checks for `fm patch` belong inside the staged callback.
