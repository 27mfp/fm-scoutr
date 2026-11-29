# Plan 003 — Refresh catalog tabs after import

> Run each verification gate in order and update plan 003 in `docs/plans/README.md` when done. Before editing, run `git diff --stat a5a6ec8..HEAD -- crates/fm-app/src/app/mod.rs crates/fm-app/src/app/ui_tests.rs`. Compare the excerpts below if the implementation has drifted.

- Priority P2 · Effort S · Fix risk low · Confidence high
- Category correctness and regression coverage · Dependencies none
- Planned at `a5a6ec8` on 2026-11-22

## Why this matters

When a reimport commits, the selected save can still resolve to its earlier snapshot. Clubs and Staff also fail to request updated rows if one of those tabs is open when the import completes. After a first import, a tab can stay on a loading message with no worker scheduled. After reimport, the tab can display and export rows from the previous snapshot.

## Current state

- In `crates/fm-app/src/app/mod.rs:685–701`, `Worker::Imported` removes the ID if it is already present, then `self.snapshots.push(snapshot)`. It refreshes the selected save's time, calls `load_selected_snapshot`, and refreshes Compare and Squad. It omits `load_catalog_rows`.
- At lines 911–923 `selected_snapshot_id` resolves the selected source path and uses `.find` to pick the first matching snapshot. `Catalog::snapshots` supplies `ORDER BY id DESC` in `crates/fm-store/src/lib.rs:187–193`, so an append can violate the ordering this lookup relies on. `Worker::Snapshots` at `app/mod.rs:657–667` shows the existing pattern for refreshing both players and catalog rows.
- `load_catalog_rows` at `app/mod.rs:1039–1074` works only for the active `View::Catalog`, clears stale rows on a changed `(snapshot ID, view)` key and starts its worker. `Worker::CatalogRows` and `Worker::CatalogRowsFailed` at lines 739–770 guard against stale replies for a different key. The render path at `app/render/catalog.rs:40–66` displays rows based on `catalog_state` and shows a waiting message when the catalog state is empty and a snapshot exists.
- `app/ui_tests.rs:523` demonstrates a headless test with startup events drained before synthetic setup. The test at line 594 sets up a fabricated save and calls `apply` with a synthetic import event.

## Scope and workflow

Edit `crates/fm-app/src/app/mod.rs` and `crates/fm-app/src/app/ui_tests.rs`. Keep SQLite schema, import writes, tab layout, save discovery, and the Tables pane's direct-save reads outside scope. Use branch `advisor/003-refresh-catalog-after-import` if desired. Use imperative commit subjects, consistent with `Keep import progress with its save`. Push or open a PR only on operator request.

## Steps

1. Add a `#[gpui::test]` regression around `Worker::Imported`. Follow the existing empty-roots and startup-event drain pattern, then inject a selected save and exercise first import with Clubs active and reimport with Staff active. In the first case assert that `catalog_loaded` becomes `(new ID, Clubs)` and the catalog enters `LoadState::Loading`. In the second case include a prior snapshot for the same path and assert that `selected_snapshot_id`, the Players load key, and the Staff load key switch to the new ID. Assert inside the same GPUI update that dispatches the import event, before background replies. Use the field shapes for `fm_store::Snapshot` already demonstrated in the name-search test. `cargo test --locked -p fm-app import_refreshes_active_catalog_view` should fail on the current code for the new assertions.
2. In `Worker::Imported`, preserve deduplication and newest-first order by snapshot ID when inserting the committed snapshot. After `load_selected_snapshot` call `load_catalog_rows`, mirroring `Worker::Snapshots`. Reuse existing per-view and per-snapshot guards. Keep the active tab and filter input state. Run `cargo test --locked -p fm-app import_refreshes_active_catalog_view` and expect exit 0.
3. Extend the test with an import for another save while the current selection remains on the same catalog tab. Assert the selected snapshot ID and in-flight catalog key stay the same. Send a stale catalog result for the earlier ID after a same-save reimport and assert that it cannot replace the new catalog load state. `cargo test --locked -p fm-app import_refreshes_active_catalog_view` must pass with all cases.

## Done criteria

- `cargo test --locked -p fm-app` and `cargo build --locked -p fm-app` exit 0. The tests use GPUI's headless platform and the build uses the existing X11 development libraries.
- The new test proves that first import and reimport schedule the active Clubs or Staff view against the committed ID, that an unrelated import preserves the current selection, and that a stale result is ignored.
- `git diff --check` exits 0 and the final diff is confined to the listed scope and the plan status row.

## Stop conditions and maintenance

Stop on incompatible state-management changes since the baseline, a need to alter the catalog schema, or verification still failing after two focused attempts. Keep the sorted snapshot list and the `(snapshot ID, view)` guard in mind when adding future worker events that append snapshots or deliver catalog rows.
