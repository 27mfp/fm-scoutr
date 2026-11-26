//! Headless tests of the window, through `gpui`'s own test platform.
//!
//! `gpui`'s `test-support` feature returns a window with no display behind it: the view mounts,
//! `alt-4` travels through the same key bindings the real window installs, a click lands on a
//! real element's bounds, and the pane reports its own layout through a debug selector. Nothing
//! here opens a window on a desktop, so a test cannot disturb a session and does not need a
//! display to exist.
//!
//! The save a window usually reads from disk is fabricated here instead: what these tests are
//! about is the tab, its binding and the pane, not save discovery, and a fixture that needs a
//! real save would only run on a machine that keeps one.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use fm_core::{Date, SaveInfo};
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{FmScoutr, View};
use crate::compare_view::NEEDS_TWO;
use crate::saves::SaveEntry;

/// A catalog path of its own, which nothing writes to: the window opens it as empty, the state
/// a first launch has.
fn scratch_catalog(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "fm-scoutr-ui-{name}-{}.sqlite3",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

/// The window, mounted headlessly, with the same key bindings `main` installs.
fn open(app: &mut TestAppContext, catalog: PathBuf) -> (Entity<FmScoutr>, &mut VisualTestContext) {
    app.update(gpui_component::init);
    let (view, cx) =
        app.add_window_view(move |window, cx| FmScoutr::new(catalog, Instant::now(), window, cx));
    let weak = view.downgrade();
    cx.update(|_, app| super::bind_switcher_keys(app, weak));
    (view, cx)
}

/// Put one save in the list and select it, which is what the window's own discovery does with
/// the first save it finds. Without a selection the window shows one line and no tabs.
fn select_a_save(view: &Entity<FmScoutr>, cx: &mut VisualTestContext) {
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves.push(SaveEntry {
                path: PathBuf::from("/nonexistent/synthetic.fm"),
                name: String::from("Synthetic"),
                file_name: String::from("synthetic.fm"),
                size_bytes: 0,
                modified: None,
                info: None,
                error: Some(String::from("fabricated for the test")),
                read_ms: 0.0,
            });
            this.selected = Some(0);
            cx.notify();
        });
    });
    cx.run_until_parked();
}

/// One fabricated save, named by the career its container would carry and timed by its file.
fn fabricated(
    career: &str,
    file_name: &str,
    game_date: Date,
    modified: Option<SystemTime>,
) -> SaveEntry {
    SaveEntry {
        path: PathBuf::from(format!("/nonexistent/{file_name}")),
        name: String::from(career),
        file_name: String::from(file_name),
        size_bytes: 148_000_000,
        modified,
        info: Some(SaveInfo {
            game: String::from("FM27"),
            build: String::from("27.0.0+2493426"),
            build_number: 2_493_426,
            known_build: true,
            db_version: String::from("27.0.0+0"),
            game_date: Some(game_date),
            time_slot: 2,
            section_schemas: Vec::new(),
        }),
        error: None,
        read_ms: 1.0,
    }
}

fn date(year: u16, month: u8, day: u8) -> Date {
    Date { year, month, day }
}

/// The view the window is showing, read through the test app rather than the context.
fn showing(view: &Entity<FmScoutr>, cx: &mut VisualTestContext) -> View {
    cx.update(|_, app| view.read(app).view)
}

#[gpui::test]
fn an_empty_root_list_offers_a_save_folder(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("empty-saves");
    let folder = catalog.with_extension("saves");
    cx.update(gpui_component::init);
    let (view, cx) = cx.add_window_view(move |window, cx| {
        FmScoutr::with_save_roots(catalog, Instant::now(), window, cx, Vec::new)
    });
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            while this.scanning {
                let event = this.events.recv_timeout(Duration::from_secs(2))
                    .expect("the empty scan completed");
                this.apply(vec![event], cx);
            }
            assert!(this.saves.is_empty());
        });
    });
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("choose-save-folder").is_some(),
        "an empty save list offered no folder picker"
    );

    // The headless platform has no directory dialog, so hand over the result of choosing a folder.
    std::fs::create_dir(&folder).expect("create the chosen folder");
    let path = folder.join("found.fm");
    std::fs::write(&path, b"not a container").expect("write the save fixture");
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.scan_save_folder(folder.clone());
            while this.save_folder_pending {
                let event = this.events.recv_timeout(Duration::from_secs(2))
                    .expect("the chosen folder scan completed");
                this.apply(vec![event], cx);
            }
            assert_eq!(this.selected_entry().map(|entry| &entry.path), Some(&path));
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("choose-save-folder").is_none());
    std::fs::remove_dir_all(&folder).expect("remove the chosen folder");
}

#[gpui::test]
fn only_the_history_table_offers_a_season_and_it_offers_the_save_s_own(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("seasons");
    let (view, cx) = open(cx, catalog.clone());
    // A save with a readable in-game date, which is what the season picker opens on. The path
    // does not exist, so every read fails: the picker is what has to draw regardless.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves.push(fabricated(
                "Seasoned",
                "seasoned.fm",
                date(2028, 7, 25),
                None,
            ));
            this.selected = Some(0);
            cx.notify();
        });
    });
    cx.run_until_parked();

    cx.simulate_keystrokes("alt-6");
    cx.run_until_parked();
    // The read runs on a worker thread, and every picker button is disabled while one runs: the
    // click below has to wait for the failure this fabricated save's path produces.
    let failed = |cx: &mut VisualTestContext| {
        cx.update(|_, app| {
            matches!(
                view.read(app).tables.state(),
                crate::tables_view::TableState::Failed { .. }
            )
        })
    };
    let mut reported = false;
    for _ in 0..100 {
        cx.run_until_parked();
        reported = failed(cx);
        if reported {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        reported,
        "a read of a nonexistent save did not report a failure"
    );
    assert_eq!(
        cx.debug_bounds("season-picker"),
        None,
        "the players table, which holds no season, offered one"
    );

    let history = cx
        .debug_bounds("table-player-season-history")
        .expect("the history table's picker button has bounds");
    cx.simulate_click(history.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("season-picker").is_some(),
        "the history table drew no season picker"
    );
    // The save's own year first, then all of them: the seasons the table holds arrive from the
    // worker, and a save this window cannot read never sends them.
    let own = cx
        .debug_bounds("season-2028")
        .expect("the save's own season has no button");
    let all = cx
        .debug_bounds("season-all")
        .expect("the all-seasons button is missing");
    assert!(
        own.left() < all.left(),
        "all seasons drew before the save's own year"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn alt_6_opens_the_tables_tab_and_the_pane_lays_out(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("alt-6");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    assert_eq!(showing(&view, cx), View::Players);
    assert_eq!(
        cx.debug_bounds("tables-pane"),
        None,
        "the tables pane drew before its tab was opened"
    );

    cx.simulate_keystrokes("alt-6");
    cx.run_until_parked();

    assert_eq!(showing(&view, cx), View::Tables);
    assert!(
        cx.debug_bounds("tables-pane").is_some(),
        "the tables pane did not lay out"
    );
    // The fabricated save's path does not exist, so the read fails; the picker is what has to
    // survive a failure, so that is what this asserts rather than any row.
    assert!(
        cx.debug_bounds("tables-picker").is_some(),
        "the table picker is missing after a failed read"
    );
    assert!(
        cx.debug_bounds("table-players").is_some(),
        "the players table's picker button is missing"
    );
    let failed = |cx: &mut VisualTestContext| {
        cx.update(|_, app| {
            matches!(
                view.read(app).tables.state(),
                crate::tables_view::TableState::Failed { .. }
            )
        })
    };
    // The read runs on a worker thread, so the failure arrives on a later turn of the window's
    // poll loop rather than during the frame the tab was opened.
    let mut reported = false;
    for _ in 0..100 {
        cx.run_until_parked();
        reported = failed(cx);
        if reported {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        reported,
        "a read of a nonexistent save did not report a failure"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn alt_4_opens_the_compare_tab_and_the_pane_lays_out(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("alt-4");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    assert_eq!(showing(&view, cx), View::Players);
    assert_eq!(
        cx.debug_bounds("compare-pane"),
        None,
        "Compare drew before it was opened"
    );

    cx.simulate_keystrokes("alt-4");
    cx.run_until_parked();

    assert_eq!(showing(&view, cx), View::Compare);
    assert!(
        cx.debug_bounds("compare-pane").is_some(),
        "the compare pane did not lay out"
    );
    // A catalog with no snapshot in it says what comparing needs rather than showing an empty
    // table.
    let needs_two = cx.update(|_, app| {
        matches!(
            view.read(app).compare.state(),
            crate::compare_view::PairState::NeedsTwo
        )
    });
    assert!(
        needs_two,
        "a window with no snapshots does not say {NEEDS_TWO:?}"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn alt_5_opens_the_saves_tab_and_the_pane_lays_out(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("alt-5");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    assert_eq!(showing(&view, cx), View::Players);
    assert_eq!(
        cx.debug_bounds("saves-pane"),
        None,
        "the saves pane drew before its tab was opened"
    );

    cx.simulate_keystrokes("alt-5");
    cx.run_until_parked();

    assert_eq!(showing(&view, cx), View::Saves);
    assert!(
        cx.debug_bounds("saves-pane").is_some(),
        "the saves pane did not lay out"
    );
    assert!(
        cx.debug_bounds("tab-saves").is_some(),
        "the Saves tab is missing from the switcher"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn clicking_the_compare_tab_is_the_same_as_its_key(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("click");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    let tab = cx
        .debug_bounds("tab-compare")
        .expect("the Compare tab has bounds");
    cx.simulate_click(tab.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(showing(&view, cx), View::Compare);
    assert!(
        cx.debug_bounds("compare-pane").is_some(),
        "the compare pane did not lay out"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn every_tab_answers_its_key(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("tabs");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    for (keys, expected) in [
        ("alt-7", View::Squad),
        ("alt-2", View::Catalog(fm_store::View::Clubs)),
        ("alt-3", View::Catalog(fm_store::View::Staff)),
        ("alt-1", View::Players),
        ("alt-4", View::Compare),
    ] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        assert_eq!(
            showing(&view, cx),
            expected,
            "{keys} did not open {expected:?}"
        );
    }
    // Every tab the switcher lists is drawn, named by the slug its own button carries.
    for view in View::ALL {
        let selector = match view.slug() {
            "players" => "tab-players",
            "clubs" => "tab-clubs",
            "staff" => "tab-staff",
            "compare" => "tab-compare",
            "saves" => "tab-saves",
            "tables" => "tab-tables",
            "squad" => "tab-squad",
            other => panic!("the {other} tab has no selector in this test"),
        };
        assert!(
            cx.debug_bounds(selector).is_some(),
            "the {} tab is missing",
            view.label()
        );
    }
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn the_sidebar_groups_saves_by_career_and_lists_the_newest_file_first(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("sidebar");
    let (view, cx) = open(cx, catalog.clone());

    // Three saves forming two careers, listed the way discovery lists them: an older Benfica file
    // first, then Chelsea's, then the newest Benfica file. The times are relative to now so that
    // this machine's own saves, which the window also reads, stay older than these three.
    let now = SystemTime::now();
    let hour = Duration::from_secs(3_600);
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves = vec![
                fabricated(
                    "Carlos Silva - Benfica",
                    "Carlos Silva - Benfica-before-logos.fm",
                    date(2026, 7, 13),
                    Some(now - 48 * hour),
                ),
                fabricated(
                    "Carlos Silva - Chelsea",
                    "last save overwrite backup.fm",
                    date(2026, 7, 20),
                    Some(now - 24 * hour),
                ),
                fabricated(
                    "Carlos Silva - Benfica",
                    "Benfica-before-startup-repair-20261110.fm",
                    date(2027, 6, 6),
                    Some(now - hour),
                ),
            ];
            this.selected = Some(2);
            cx.notify();
        });
    });
    cx.run_until_parked();

    let bounds =
        |cx: &mut VisualTestContext, selector: &'static str| match cx.debug_bounds(selector) {
            Some(bounds) => bounds,
            None => panic!("{selector} did not lay out"),
        };
    let benfica = bounds(cx, "career-Carlos Silva - Benfica");
    let newest = bounds(cx, "save-2");
    let older = bounds(cx, "save-0");
    let chelsea = bounds(cx, "career-Carlos Silva - Chelsea");
    let backup = bounds(cx, "save-1");

    // One heading per career, the more recently written career first, and inside a career the
    // file written last above the file written before it.
    assert!(
        benfica.top() < newest.top(),
        "the newest Benfica save drew above its own career heading"
    );
    assert!(
        newest.bottom() <= older.top(),
        "the older Benfica save drew above the newer one"
    );
    assert!(
        older.top() < chelsea.top(),
        "the Benfica career did not stay above Chelsea's"
    );
    assert!(
        chelsea.top() < backup.top(),
        "Chelsea's only save drew above its heading"
    );
    assert!(
        cx.debug_bounds("career-Carlos Silva - Porto").is_none(),
        "a career nobody has drew a heading"
    );

    // A heading folds its saves away and gives them back, and it stays to be clicked again. The
    // test platform keeps the last bounds an element drew, so a folded row cannot be read by its
    // absence: the fold shows as the career below moving up into the space the rows gave back.
    let chelsea_before = chelsea.top();
    cx.simulate_click(benfica.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let chelsea_folded = bounds(cx, "career-Carlos Silva - Chelsea").top();
    assert!(
        chelsea_folded < chelsea_before,
        "a click on the heading did not fold its saves away"
    );
    let benfica = bounds(cx, "career-Carlos Silva - Benfica");
    assert!(
        benfica.top() < chelsea_folded,
        "the heading folded itself away with its saves"
    );
    cx.simulate_click(benfica.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let chelsea_open = bounds(cx, "career-Carlos Silva - Chelsea").top();
    assert!(
        chelsea_open > chelsea_folded,
        "a second click did not open the career again"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn alt_7_opens_the_squad_tab_and_the_pane_lays_out(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("squad");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    cx.simulate_keystrokes("alt-7");
    cx.run_until_parked();

    assert_eq!(showing(&view, cx), View::Squad);
    // The fabricated save does not exist, so the read fails — and the pane still lays out and
    // says why rather than blanking the window.
    assert!(
        cx.debug_bounds("squad-pane").is_some(),
        "the squad pane did not lay out"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn changing_a_name_does_not_open_the_catalog_on_the_ui_thread(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("missing-search-catalog");
    let clock = cx.background_executor.clone();
    cx.update(gpui_component::init);
    let (view, cx) = cx.add_window_view(move |window, cx| {
        FmScoutr::with_save_roots(catalog, Instant::now(), window, cx, Vec::new)
    });
    cx.update(|_, app| view.update(app, |this, cx| {
        let mut snapshots_loaded = false;
        while this.scanning || !snapshots_loaded {
            let event = this.events.recv_timeout(Duration::from_secs(2))
                .expect("startup workers replied");
            snapshots_loaded |= matches!(event, super::Worker::Snapshots(_));
            this.apply(vec![event], cx);
        }
    }));
    select_a_save(&view, cx);
    let input = cx.update(|_, app| view.update(app, |this, _| {
        this.snapshots.push(fm_store::Snapshot {
            id: 1,
            source: this.saves[0].path.display().to_string(),
            save_name: String::from("Synthetic"),
            game: String::from("FM27"),
            build: String::new(),
            game_date: None,
            size_bytes: 0,
            imported_at: String::new(),
        });
        this.inputs.search.clone()
    }));
    cx.update(|window, app| input.update(app, |state, cx| state.set_value("s", window, cx)));

    assert!(
        cx.update(|_, app| view.read(app).search_error.is_none()),
        "the keystroke opened the missing catalog before returning"
    );

    clock.advance_clock(Duration::from_millis(150));
    cx.run_until_parked();
    let earlier = cx.update(|_, app| view.read(app).name_request);
    cx.update(|window, app| input.update(app, |state, cx| state.set_value("sil", window, cx)));
    clock.advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    cx.update(|_, app| view.update(app, |this, cx| {
        assert!(this.name_query_pending());
        this.apply(vec![super::Worker::NameMatches {
            request: earlier,
            result: Err(String::from("stale result")),
        }], cx);
        assert!(this.search_error.is_none());
    }));

    clock.advance_clock(Duration::from_millis(150));
    cx.run_until_parked();
    cx.update(|_, app| view.update(app, |this, cx| {
        loop {
            let event = this.events.recv_timeout(Duration::from_secs(2))
                .expect("the debounced worker replied");
            if let super::Worker::NameMatches { request, .. } = &event {
                assert_eq!(*request, this.name_request);
                this.apply(vec![event], cx);
                break;
            }
        }
        assert!(!this.name_query_pending());
        assert!(this.search_error.as_deref().unwrap().starts_with("the name search failed"));
    }));

}

#[gpui::test]
fn import_progress_follows_the_save_being_imported(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("import-progress");
    cx.update(gpui_component::init);
    let (view, cx) = cx.add_window_view(move |window, cx| {
        FmScoutr::with_save_roots(catalog, Instant::now(), window, cx, Vec::new)
    });
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves = vec![
                fabricated("First", "first.fm", date(2028, 7, 25), None),
                fabricated("Other", "other.fm", date(2028, 7, 26), None),
            ];
            this.selected = Some(0);
            this.import = Some(super::ImportState {
                save: this.saves[0].path.clone(),
                completed: 0,
                total: 1,
                table: String::from("players"),
                rows: 0,
                lines: Vec::new(),
                error: None,
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    // GPUI keeps the last bounds an element drew. Compare the tabs' positions to see
    // whether the progress panel still occupies space above them.
    let tab_top = |cx: &mut VisualTestContext| cx.debug_bounds("tab-players").unwrap().top();
    let importing = tab_top(cx);

    cx.update(|_, app| view.update(app, |this, cx| this.select(1, cx)));
    cx.run_until_parked();
    let other = tab_top(cx);
    assert!(other < importing, "the first save's import is shown under another save");

    cx.update(|_, app| view.update(app, |this, cx| this.select(0, cx)));
    cx.run_until_parked();
    assert_eq!(tab_top(cx), importing);

    cx.update(|_, app| view.update(app, |this, cx| {
        this.apply(vec![super::Worker::ImportFailed(String::from("failed to read save"))], cx);
        assert!(!this.import_running(), "a failed import still prevented another attempt");
    }));
    cx.run_until_parked();
    assert!(tab_top(cx) > other);
}

#[test]
fn the_save_watcher_exits_when_its_window_closes_with_no_disk_changes() {
    let (sender, events) = std::sync::mpsc::channel();
    let watch = FmScoutr::start_save_watch(sender, Vec::new);
    let thread = watch.thread.clone();
    drop(watch);
    thread.unpark();

    assert_eq!(
        events.recv_timeout(Duration::from_secs(1)).err(),
        Some(std::sync::mpsc::RecvTimeoutError::Disconnected),
        "the watcher still holds its event sender after the window closed"
    );
}

#[gpui::test]
fn the_catalog_footer_has_room_for_a_path_and_an_error(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("catalog-footer");
    let same_length_error = catalog.display().to_string();
    let (view, cx) = open(cx, catalog);
    cx.run_until_parked();
    let footer = cx.debug_bounds("catalog-footer").expect("the catalog footer");
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.catalog_error = Some(same_length_error);
            cx.notify();
        });
    });
    cx.run_until_parked();
    let with_error = cx.debug_bounds("catalog-footer").expect("the footer with an error");
    assert!(
        footer.size.height < with_error.size.height,
        "the catalog footer already used the error line before there was an error"
    );
}
