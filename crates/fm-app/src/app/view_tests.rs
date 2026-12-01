//! Headless tests of the panes outside the Players tab: Compare, Squad, Tables, Saves, Clubs,
//! Staff and the sidebar. They mount the window the way `ui_tests` does and fabricate what a
//! worker would have read, so no test needs a save or a catalog with rows in it.

use std::time::Instant;

use gpui::TestAppContext;

use super::View;
use super::ui_tests::{open, scratch_catalog, select_a_save};
use crate::compare_view::{CompareRead, KeysState};

/// Let the workers the window starts on its own (save discovery, the snapshot list) finish, so
/// a late empty result cannot replace what a test fabricates.
pub(super) fn settle(view: &gpui::Entity<super::FmScoutr>, cx: &mut gpui::VisualTestContext) {
    for _ in 0..200 {
        cx.run_until_parked();
        if !cx.update(|_, app| view.read(app).scanning) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
}

/// Run the window's poll loop until `done` holds, for a worker that reports on a later turn.
pub(super) fn wait_for(
    cx: &mut gpui::VisualTestContext,
    mut done: impl FnMut(&mut gpui::VisualTestContext) -> bool,
) -> bool {
    for _ in 0..200 {
        cx.run_until_parked();
        if done(cx) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

fn snapshot(id: i64) -> fm_store::Snapshot {
    fm_store::Snapshot {
        id,
        source: String::from("/nonexistent/synthetic.fm"),
        save_name: format!("synthetic {id}"),
        game: String::from("FM27"),
        build: String::from("2700"),
        game_date: Some(String::from("2027-08-01")),
        size_bytes: 1,
        imported_at: String::from("2027-08-01 12:00:00"),
    }
}

fn league_tables() -> fm_store::TableDiff {
    fm_store::TableDiff {
        table: "league-tables",
        key: &["uid"],
        old_imported: true,
        new_imported: true,
        comparable: true,
        old_rows: 400,
        new_rows: 400,
        unchanged: 300,
        added: 0,
        removed: 0,
        keys_added: 0,
        keys_removed: 0,
        keys_changed: 100,
    }
}

/// The review's freeze: a league table's `rows` field is one JSON value of tens of thousands of
/// characters, and the pane laid each one out in full on every frame. The lines now arrive cut,
/// so drawing a hundred of them, and coming back to the tab, is quick.
#[gpui::test]
fn compare_keys_with_huge_values_draw_without_freezing(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("compare-huge");
    let (view, cx) = open(cx, catalog.clone());
    settle(&view, cx);
    select_a_save(&view, cx);
    cx.update(|_, app| {
        view.update(app, |this, _| {
            this.snapshots = vec![snapshot(2), snapshot(1)]
        });
    });
    cx.simulate_keystrokes("alt-4");
    // The pair's read of a catalog with nothing in it fails on a worker; wait for that before
    // putting the fabricated read in its place.
    assert!(wait_for(cx, |cx| cx.update(|_, app| matches!(
        view.read(app).compare.state(),
        crate::compare_view::PairState::Failed { .. }
    ))));

    let huge = format!(
        "[{}]",
        "{\"club\":1,\"points\":3,\"played\":38},".repeat(4000)
    );
    let rows = (0..100)
        .map(|uid| fm_store::RowDiff {
            key: vec![uid.to_string()],
            name: None,
            change: fm_store::Change::Changed,
            fields: vec![fm_store::FieldChange {
                path: String::from("rows"),
                old: huge.clone(),
                new: huge.clone(),
            }],
        })
        .collect::<Vec<_>>();
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.compare.reading(1, 2);
            this.compare.finish(
                1,
                2,
                CompareRead::Tables(Box::new(fm_store::SnapshotDiff {
                    old: snapshot(1),
                    new: snapshot(2),
                    tables: vec![league_tables()],
                })),
            );
            assert!(this.compare.select_table("league-tables").is_some());
            this.compare.finish(
                1,
                2,
                CompareRead::Keys {
                    table: "league-tables",
                    lines: crate::compare_view::key_lines(&rows, &["uid"]),
                },
            );
            cx.notify();
        });
    });
    let started = Instant::now();
    cx.run_until_parked();
    let state = cx.update(|_, app| {
        let this = view.read(app);
        format!(
            "{:?} {} {}",
            this.view,
            this.snapshots.len(),
            match this.compare.state() {
                crate::compare_view::PairState::NeedsTwo => "needs two",
                crate::compare_view::PairState::Comparing { .. } => "comparing",
                crate::compare_view::PairState::Failed { .. } => "failed",
                crate::compare_view::PairState::Ready { .. } => "ready",
            }
        )
    });
    assert!(cx.debug_bounds("compare-tables").is_some(), "{state}");
    assert!(cx.debug_bounds("compare-field-0-0").is_some());
    // Leave the tab and come back: the lines are kept, not rebuilt.
    cx.simulate_keystrokes("alt-1");
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-4");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, app| view.read(app).view), View::Compare);
    let ready = cx.update(|_, app| {
        matches!(view.read(app).compare.keys(), KeysState::Ready { lines, .. } if lines.len() == 100)
    });
    assert!(ready, "returning to the tab dropped the key lines");
    assert!(
        started.elapsed().as_secs_f64() < 5.0,
        "drawing the cut lines took {:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_file(&catalog);
}
