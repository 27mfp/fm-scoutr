# Plan 002 — Publish backups only after validation

> Run each verification gate in order and update plan 002 in `docs/plans/README.md` when done. Before editing, run `git diff --stat a5a6ec8..HEAD -- crates/fm-core/Cargo.toml Cargo.lock crates/fm-core/src/backup.rs crates/fm-core/src/backup/tests.rs docs/verification.md`. A `tempfile` dependency added by plan 001 is expected. Recheck the excerpts below if the backup implementation has drifted.

- Priority P1 · Effort M · Fix risk medium · Confidence high
- Category correctness and data integrity · Depends on 001 for dependency integration order
- Planned at `a5a6ec8` on 2026-11-22

## Why this matters

Backup copies are written to a name that listings already recognize. A copy error can leave a partial file visible, and same-timestamp writes to the same name can overwrite a previous copy. Restore uses one staging name per target, so overlapping restores can interfere with each other's validation and cleanup. Each operation needs ownership of its staging file, and a backup should become listable only once validated.

## Current state

- `crates/fm-core/src/backup.rs:82–96` calls `fs::copy(save, &path)?` and verifies only after the final path exists. `folder_backups` at lines 430–453 builds its list from parseable names and metadata. `file_name` and `parse_name` use a millisecond timestamp, an in-game date or `no-date`, and the career tag, with compatibility for legacy untagged files.
- `backup.rs:199–227` copies to `partial_path(target)`, verifies, backs up an existing valid target, then renames the candidate. `partial_path` appends `.restoring` to the destination. `verify_copy` checks size, container readability and career name. `backup` and `restore` both return the paths they evicted.
- `backup/tests.rs:142` writes synthetic fixtures. Reuse `Scratch` and the existing career-specific retention, legacy listing, byte round trip, and restore rollback tests. `docs/verification.md:299–322` documents retention and restore behavior.

## Scope and workflow

Edit `crates/fm-core/src/backup.rs`, `crates/fm-core/src/backup/tests.rs`, and `docs/verification.md`. Reuse the `tempfile` dependency from plan 001. If implementing independently, add the existing `tempfile` version to `crates/fm-core/Cargo.toml` and update `Cargo.lock` as in plan 001. Preserve the current backup naming grammar, restoring rules, career tags, and CLI/GUI signatures. Keep global file-locking policy for other applications, save parsing, and changes to how careers are identified outside this plan. Use branch `advisor/002-publish-validated-backups` for an independent implementation and imperative commit subjects. Push or open a PR only on operator request.

## Steps

1. Introduce a private backup-module function to create an owned temporary file in the destination directory, copy through its already-open file handle, preserve source permissions, and run the existing `verify_copy` against the staged path. Sync the candidate before publication. Choose temporary names that `parse_name` rejects. Return the owned file and let its drop clean up on early returns. In `restore`, use it in place of `partial_path` and publish with atomic replacement after the target backup succeeds. Keep the source and target validation and existing `--force` policy. Remove `RESTORING_SUFFIX` and update `docs/verification.md` to say the candidate is staged in the same directory. Run `cargo test --locked -p fm-core backup::tests` and expect exit 0.
2. Use the same helper in `backup`. Publish with `persist_noclobber`. On a filename collision, retain ownership of the staged file and retry with the next representable millisecond in the existing naming grammar. Report the timestamp carried by the actual path. A non-collision I/O error propagates and cleans up staging. Run retention only after successful publication. Serialize backup publication plus retention per backup folder with a stable lock file ignored by `folder_backups`. Keep its handle for the full critical section and leave its pathname in place between runs so independent processes lock the same file. Limit lock acquisition to `backup`, since `restore` calls `backup` to preserve the target. Keep the existing retention ordering and the rule protecting the backup made by the current operation. Run `cargo test --locked -p fm-core backup::tests` and expect exit 0.
3. Add synthetic regression tests that inject a source size mismatch or checked-copy failure and verify the directory listing contains no new backup, staging is cleaned up, and an existing good copy stays intact. Exercise the no-clobber path with a preexisting same-timestamp filename using an explicitly supplied timestamp at the private publication boundary. Check the original bytes and the new file's parsed timestamp. Add a restore failure test that verifies the destination bytes and staging cleanup. Use fixture bytes and deterministic error paths, with no timing sleeps or real saves. Run `cargo test --locked -p fm-core backup::tests` and expect the new cases to pass.

## Done criteria

- `cargo test --locked -p fm-core -p fm-store -p fm-cli`, `cargo build --locked --bins -p fm-cli`, and `cargo clippy --locked --all-targets -p fm-core -p fm-store -p fm-cli` exit 0. CI permits existing Clippy warnings.
- Tests cover failed copy cleanup, retention by career, unchanged legacy listings, timestamp collision handling, and byte-identical restore.
- `git diff --check` exits 0 and the final diff is confined to the listed scope and the plan status row.

## Stop conditions and maintenance

Stop on incompatible drift, a required format migration, a destination filesystem that cannot support the chosen publication or locking primitives, or a verification failure that persists after two focused attempts. Review that restoration does not acquire a lock recursively, and that only completed backup files can match the listing grammar. Any future backup writer must hold the same folder lock when publishing and pruning.

During implementation review, also serialize cooperating restores in each destination directory using a stable advisory lock distinct from the backup-folder lock. Hold it from target validation through the pre-restore backup and publication, so each restore protects the version it actually replaces. Document the guarantee and cover it with a deterministic test where practical.
