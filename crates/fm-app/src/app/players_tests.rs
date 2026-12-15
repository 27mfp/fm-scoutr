//! Headless tests of the Players tab: its table, filters, profile drawer and the reader's own
//! lists beside them. They follow `ui_tests.rs`: a fabricated save and snapshot, rows put in
//! place of the catalog read, and clicks on real element bounds.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{FmScoutr, LoadState};
use crate::filters::PlayerView;

fn scratch_catalog(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "fm-scoutr-players-{name}-{}.sqlite3",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

fn open(app: &mut TestAppContext, catalog: PathBuf) -> (Entity<FmScoutr>, &mut VisualTestContext) {
    app.update(gpui_component::init);
    let (view, cx) = app.add_window_view(move |window, cx| {
        FmScoutr::with_save_roots(catalog, Instant::now(), window, cx, Vec::new)
    });
    let weak = view.downgrade();
    cx.update(|_, app| super::bind_switcher_keys(app, weak));
    // Let discovery and the snapshot list settle, so a late empty result cannot replace the
    // fixture below.
    for _ in 0..200 {
        cx.run_until_parked();
        if !cx.update(|_, app| view.read(app).scanning) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..20 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    (view, cx)
}

/// One player row; `uid` doubles as the ordinal-independent identity the tests follow.
pub(super) fn row(uid: i64, name: &str, club: (i64, &str), age: i64) -> fm_store::PlayerRow {
    fm_store::PlayerRow {
        uid,
        unique_id: None,
        name: name.into(),
        club_uid: Some(club.0),
        club: Some(club.1.into()),
        club_gender: None,
        nation_id: None,
        age: Some(age),
        current_ability: 100 + uid % 50,
        potential_ability: Some(150),
        wage: None,
        contract_end: None,
        transfer_value: None,
        positions: vec!["ST".into(), "AM (C)".into()],
        position_ratings: Vec::new(),
    }
}

/// A selected save of the career `Synthetic`, its snapshot 17, and these rows loaded from it.
pub(super) fn load(
    view: &Entity<FmScoutr>,
    cx: &mut VisualTestContext,
    rows: Vec<fm_store::PlayerRow>,
) {
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves = vec![crate::saves::SaveEntry {
                path: PathBuf::from("/nonexistent/synthetic.fm"),
                name: String::from("Synthetic"),
                file_name: String::from("synthetic.fm"),
                size_bytes: 0,
                modified: None,
                info: None,
                error: None,
                read_ms: 0.0,
            }];
            this.selected = Some(0);
            this.snapshots = vec![fm_store::Snapshot {
                id: 17,
                source: "/nonexistent/synthetic.fm".into(),
                save_name: "Synthetic".into(),
                game: "FM27".into(),
                build: "test".into(),
                game_date: None,
                size_bytes: 42,
                imported_at: "2026-11-26 00:00:00".into(),
            }];
            this.loaded_for = Some(17);
            this.players_state = LoadState::Ready;
            this.players = Rc::new(rows.into_iter().map(PlayerView::new).collect());
            this.table = None;
            this.refilter(cx);
        });
    });
    cx.run_until_parked();
}

fn roster(count: i64) -> Vec<fm_store::PlayerRow> {
    (0..count)
        .map(|uid| {
            let club = if uid % 2 == 0 {
                (1487, "SL Benfica")
            } else {
                (9000, "FC Porto")
            };
            row(uid, &format!("Player {uid:03}"), club, 18 + uid % 20)
        })
        .collect()
}

fn table(
    view: &Entity<FmScoutr>,
    cx: &mut VisualTestContext,
) -> Entity<crate::players_table::PlayerTableState> {
    cx.update(|_, app| {
        view.read(app)
            .table
            .clone()
            .expect("the players table was built")
    })
}

fn set_input(
    cx: &mut VisualTestContext,
    input: &Entity<gpui_component::input::InputState>,
    text: &str,
) {
    cx.update(|window, app| {
        input.update(app, |state, cx| {
            state.set_value(text.to_owned(), window, cx)
        })
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_selection_follows_the_player_through_a_filter_and_a_sort(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("selection-uid");
    let (view, cx) = open(cx, catalog.clone());
    load(&view, cx, roster(6));
    let table = table(&view, cx);

    // Row 3 is uid 3 in the catalog's order: Player 003, at FC Porto.
    cx.update(|_, app| table.update(app, |state, cx| state.set_selected_row(3, cx)));
    cx.run_until_parked();
    let selected = |cx: &mut VisualTestContext| {
        cx.update(|_, app| {
            let state = table.read(app);
            let delegate = state.delegate();
            (
                delegate.selected_uid(),
                delegate.selected_row(),
                state.selected_row(),
            )
        })
    };
    assert_eq!(selected(cx), (Some(3), Some(3), Some(3)));

    // Keep FC Porto only: uids 1, 3, 5. The player moves to row 1; the table's own highlight,
    // which would now sit on uid 5, is dropped.
    let club = cx.update(|_, app| view.read(app).inputs.club.clone());
    set_input(cx, &club, "Porto");
    let (uid, row, table_row) = selected(cx);
    assert_eq!((uid, row), (Some(3), Some(1)));
    assert_eq!(
        table_row, None,
        "the row-position highlight survived the filter"
    );

    // Close the drawer and sort by name, descending: 5, 3, 1 — still row 1, by uid.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.player_profile = None;
            cx.notify();
        })
    });
    cx.run_until_parked();
    let name = cx.debug_bounds("sort-name").expect("name header");
    cx.simulate_click(name.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.simulate_click(name.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(selected(cx), (Some(3), Some(1), None));

    // A filter that drops the player keeps the uid but shows no row for it.
    set_input(cx, &club, "Benfica");
    assert_eq!(selected(cx), (Some(3), None, None));
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn sorting_and_filtering_scroll_back_to_the_first_row(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("scroll-reset");
    let (view, cx) = open(cx, catalog.clone());
    cx.simulate_resize(gpui::size(gpui::px(1320.), gpui::px(900.)));
    load(&view, cx, roster(300));
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.managed_club = Some((1487, String::from("SL Benfica")));
            cx.notify();
        });
    });
    cx.run_until_parked();
    let table = table(&view, cx);
    let top = |cx: &mut VisualTestContext| {
        cx.update(|_, app| {
            // A pending scroll counts as where the table is going; otherwise the offset says
            // how far below the first row the table is (zero at the top).
            let handle = &table.read(app).vertical_scroll_handle;
            let state = handle.0.borrow();
            match &state.deferred_scroll_to_item {
                Some(deferred) => deferred.item_index as f32,
                None => -f32::from(state.base_handle.offset().y),
            }
        })
    };
    let scroll_down = |cx: &mut VisualTestContext| {
        cx.update(|_, app| table.update(app, |state, cx| state.scroll_to_row(200, cx)));
        cx.run_until_parked();
    };

    scroll_down(cx);
    assert!(top(cx) > 0., "the fixture did not scroll");
    let my_club = cx.debug_bounds("my-club-filter").expect("my club filter");
    cx.simulate_click(my_club.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, app| view.read(app).visible.len()), 150);
    assert_eq!(top(cx), 0., "My club only kept the old scroll position");

    scroll_down(cx);
    let age = cx.debug_bounds("sort-age").expect("age header");
    cx.simulate_click(age.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(top(cx), 0., "a sort kept the old scroll position");

    // A refilter that keeps the same rows (a name search result arriving, say) is not a
    // change, and leaves the reader where they were.
    scroll_down(cx);
    cx.update(|_, app| view.update(app, |this, cx| this.refilter(cx)));
    cx.run_until_parked();
    assert!(top(cx) > 0., "an unchanged row set moved the table");
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn the_comparison_covers_the_drawer_and_keeps_its_names_in_view(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("comparison-cover");
    let (view, cx) = open(cx, catalog.clone());
    load(&view, cx, roster(4));
    let table = table(&view, cx);
    cx.update(|_, app| table.update(app, |state, cx| state.set_selected_row(1, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("player-profile-popup").is_some());

    let player = |uid: i64, name: &str| crate::player_compare::ComparePlayer {
        uid,
        unique_id: None,
        name: name.into(),
        club_uid: None,
        club: None,
        age: Some(24),
        current_ability: 100,
        potential_ability: Some(150),
        position: String::from("ST"),
        attributes: std::collections::BTreeMap::new(),
        wage: None,
        contract_end: None,
        transfer_value: None,
        height_cm: None,
        preferred_foot: None,
    };
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.player_comparison = Some(crate::player_compare::PlayerComparison::new(
                player(1, "Left"),
                player(2, "Right"),
            ));
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("player-comparison-popup").is_some());
    // Debug bounds outlive the frame that drew them, so ask the window rather than the frame.
    assert!(
        !cx.update(|_, app| view.read(app).profile_drawer_shown()),
        "the drawer (and its Compare tooltip) was drawn under the comparison"
    );
    let columns = cx
        .debug_bounds("player-comparison-columns")
        .expect("the comparison's column names");
    let close = cx
        .debug_bounds("player-comparison-close")
        .expect("comparison close");
    assert!(
        columns.top() > close.top(),
        "the names sit under the header"
    );

    cx.simulate_click(close.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.update(|_, app| view.read(app).profile_drawer_shown()),
        "closing the comparison did not return to the drawer"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn edit_is_disabled_with_its_reason_before_the_click(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("edit-refusal");
    let (view, cx) = open(cx, catalog.clone());
    cx.simulate_resize(gpui::size(gpui::px(1320.), gpui::px(1000.)));
    load(&view, cx, roster(2));
    // The file was written after the snapshot was imported.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves[0].modified = Some(std::time::SystemTime::now());
            this.player_profile = Some(super::OpenPlayerProfile {
                save_id: 17,
                ordinal: 0,
                row: this.players[0].row.clone(),
                detail: super::PlayerProfileLoad::Ready(r#"{"uid":0,"attributes":{}}"#.into()),
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    let refusal = cx.update(|_, app| view.read(app).player_edit_refusal());
    assert_eq!(refusal, Some(super::edit::WRITTEN_BEFORE_EDITING));
    assert!(cx.debug_bounds("player-edit-refusal").is_some());
    let edit = cx.debug_bounds("player-edit-toggle").expect("edit button");
    cx.simulate_click(edit.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.update(|_, app| view.read(app).player_edit.is_none()),
        "a disabled Edit opened the editor"
    );

    // Once the snapshot is current again, the same button opens the editor.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves[0].modified = None;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view.read(app).player_edit_refusal()),
        None
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn a_star_from_the_table_or_the_drawer_is_kept_and_filters_the_rows(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("shortlist");
    let file = catalog.with_extension("shortlist.json");
    let _ = std::fs::remove_file(&file);
    let (view, cx) = open(cx, catalog.clone());
    load(&view, cx, roster(4));
    let table = table(&view, cx);
    let visible_uids = |cx: &mut VisualTestContext| {
        cx.update(|_, app| {
            let this = view.read(app);
            this.visible
                .iter()
                .map(|&index| this.players[index as usize].row.uid)
                .collect::<Vec<_>>()
        })
    };

    // A star in the table stars that row's player and is not a row click: no drawer opens.
    let star = cx.debug_bounds("player-star-2").expect("row 2's star");
    cx.simulate_click(star.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).is_shortlisted(2)));
    assert!(
        cx.update(|_, app| view.read(app).player_profile.is_none()),
        "the star opened the profile"
    );

    // The drawer's button stars the open player.
    cx.update(|_, app| table.update(app, |state, cx| state.set_selected_row(1, cx)));
    cx.run_until_parked();
    let toggle = cx
        .debug_bounds("player-shortlist-toggle")
        .expect("the drawer's shortlist button");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).is_shortlisted(1)));
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.player_profile = None;
            cx.notify();
        })
    });
    cx.run_until_parked();

    let filter = cx
        .debug_bounds("shortlist-filter")
        .expect("shortlist filter");
    cx.simulate_click(filter.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(visible_uids(cx), vec![1, 2]);

    // Unstarring under the filter drops the row at once.
    let star = cx.debug_bounds("player-star-0").expect("row 0's star");
    cx.simulate_click(star.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(visible_uids(cx), vec![2]);

    // The file beside the catalog holds the career's stars; the save path is never written.
    let stored = crate::shortlist::load_from(&file);
    assert!(stored.contains("Synthetic", 2));
    assert!(!stored.contains("Synthetic", 1));
    assert!(!std::path::Path::new("/nonexistent/synthetic.fm").exists());
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn the_shortlist_is_read_back_when_the_window_opens(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("shortlist-reload");
    let file = catalog.with_extension("shortlist.json");
    let mut stored = crate::shortlist::Shortlist::default();
    stored.toggle("Synthetic", 3);
    stored.toggle("Another career", 1);
    crate::shortlist::save_to(&file, &stored).expect("write the shortlist");
    let (view, cx) = open(cx, catalog.clone());
    load(&view, cx, roster(4));
    assert!(cx.update(|_, app| view.read(app).is_shortlisted(3)));
    assert!(
        !cx.update(|_, app| view.read(app).is_shortlisted(1)),
        "another career's star leaked into this one"
    );
    let starred = cx.update(|_, app| {
        let state = view.read(app).table.clone().expect("table");
        state.read(app).delegate().is_starred_row(3)
    });
    assert!(starred, "the table does not draw the stored star");
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn a_filter_saved_under_a_name_is_applied_deleted_and_kept_in_its_file(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("saved-filters");
    let file = catalog.with_extension("saved-filters.json");
    let _ = std::fs::remove_file(&file);
    let (view, cx) = open(cx, catalog.clone());
    load(&view, cx, roster(6));
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let visible = |cx: &mut VisualTestContext| cx.update(|_, app| view.read(app).visible.len());

    // FC Porto holds uids 1, 3, 5 with CA 101, 103, 105: CA from 103 keeps two of them.
    let (club, ca_min, name) = cx.update(|_, app| {
        let this = view.read(app);
        (
            this.inputs.club.clone(),
            this.inputs.ca_min.clone(),
            this.saved_filter_name.clone(),
        )
    });
    set_input(cx, &club, "Porto");
    set_input(cx, &ca_min, "103");
    assert_eq!(visible(cx), 2);
    click(cx, "saved-filter-toggle");
    set_input(cx, &name, "Porto regulars");
    click(cx, "save-player-filter");
    let stored = crate::saved_filters::load_from(&file);
    assert_eq!(stored.filters.len(), 1);
    assert_eq!(stored.filters[0].name, "Porto regulars");
    assert_eq!(stored.filters[0].fields.len(), 2);

    click(cx, "clear-player-filters");
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.show_ability_filters = false;
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(visible(cx), 6);

    // Applying puts the text back, opens the group holding a value and filters again.
    click(cx, "apply-saved-filter-0");
    let (club_text, ca_text, abilities_open) = cx.update(|_, app| {
        let this = view.read(app);
        (
            this.inputs.club.read(app).value().to_string(),
            this.inputs.ca_min.read(app).value().to_string(),
            this.show_ability_filters,
        )
    });
    assert_eq!((club_text.as_str(), ca_text.as_str()), ("Porto", "103"));
    assert!(
        abilities_open,
        "the group holding the CA bound stayed folded"
    );
    assert_eq!(visible(cx), 2);

    click(cx, "delete-saved-filter-0");
    assert!(crate::saved_filters::load_from(&file).filters.is_empty());
    assert!(cx.update(|_, app| view.read(app).saved_filters.filters.is_empty()));
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn saved_filters_are_read_back_when_the_window_opens(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("saved-filters-reload");
    let file = catalog.with_extension("saved-filters.json");
    let mut stored = crate::saved_filters::SavedFilters::default();
    let mut texts: [String; 13] = Default::default();
    texts[1] = String::from("Benfica");
    stored.save(crate::saved_filters::SavedFilter::new(
        "Benfica", &texts, false, false,
    ));
    crate::saved_filters::save_to(&file, &stored).expect("write the saved filters");
    let (view, cx) = open(cx, catalog.clone());
    load(&view, cx, roster(6));
    assert_eq!(
        cx.update(|_, app| view.read(app).saved_filters.clone()),
        stored
    );
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.apply_saved_filter("Benfica", window, cx)
        })
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|_, app| view.read(app).visible.len()), 3);
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&catalog);
}

/// The open player's history load, in words the assertions can compare.
fn history_state(view: &Entity<FmScoutr>, cx: &mut VisualTestContext) -> Option<(i64, String)> {
    cx.update(|_, app| {
        view.read(app).player_history.as_ref().map(|history| {
            let state = match &history.load {
                super::HistoryLoad::Loading => String::from("loading"),
                super::HistoryLoad::NotImported => String::from("not imported"),
                super::HistoryLoad::Ready(lines) => format!("{} lines", lines.len()),
                super::HistoryLoad::Failed(_) => String::from("failed"),
            };
            (history.uid, state)
        })
    })
}

#[gpui::test]
fn season_history_loads_on_its_tab_and_a_late_reply_is_discarded(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("season-history");
    let (view, cx) = open(cx, catalog.clone());
    load(&view, cx, roster(4));
    let table = table(&view, cx);
    cx.update(|_, app| table.update(app, |state, cx| state.set_selected_row(1, cx)));
    cx.run_until_parked();
    // The profile read needs a real catalog; give the drawer a decoded record instead.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            if let Some(profile) = this.player_profile.as_mut() {
                profile.detail = super::PlayerProfileLoad::Ready(r#"{"uid":1}"#.into());
            }
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(
        history_state(&view, cx),
        None,
        "history was read before its tab"
    );

    // The History tab starts a read on a worker; the window keeps drawing while it runs. The
    // scratch catalog has no snapshot 17, so this read ends in an error.
    let tab = cx.debug_bounds("profile-tab-4").expect("the History tab");
    cx.simulate_click(tab.center(), gpui::Modifiers::none());
    assert_eq!(
        history_state(&view, cx).map(|(uid, _)| uid),
        Some(1),
        "the tab started no read for the open player"
    );
    for _ in 0..200 {
        cx.run_until_parked();
        if history_state(&view, cx).is_some_and(|(_, state)| state != "loading") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(history_state(&view, cx), Some((1, String::from("failed"))));

    // Another player's drawer: a reply still in flight for player 1 is late and dropped, and
    // the answer for player 3 fills the tab once.
    cx.update(|_, app| table.update(app, |state, cx| state.set_selected_row(3, cx)));
    cx.run_until_parked();
    let line = crate::app::player_profile_data::SeasonLine {
        season: Some(2026),
        club: Some(String::from("Benfica")),
        kind: "League",
        appearances: Some(30),
        goals: Some(12),
        assists: Some(4),
        rating: Some(7.2),
    };
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.player_history = Some(super::PlayerHistory {
                save_id: 17,
                uid: 3,
                load: super::HistoryLoad::Loading,
            });
            this.apply(
                vec![
                    super::Worker::PlayerHistory {
                        save_id: 17,
                        uid: 1,
                        result: Ok(Some(vec![line.clone(), line.clone()])),
                    },
                    super::Worker::PlayerHistory {
                        save_id: 99,
                        uid: 3,
                        result: Ok(Some(vec![line.clone(), line.clone()])),
                    },
                ],
                cx,
            );
        })
    });
    assert_eq!(
        history_state(&view, cx),
        Some((3, String::from("loading"))),
        "a reply for another player or snapshot filled the tab"
    );
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.apply(
                vec![
                    super::Worker::PlayerHistory {
                        save_id: 17,
                        uid: 3,
                        result: Ok(None),
                    },
                    super::Worker::PlayerHistory {
                        save_id: 17,
                        uid: 3,
                        result: Ok(Some(vec![line.clone()])),
                    },
                ],
                cx,
            );
        })
    });
    assert_eq!(
        history_state(&view, cx),
        Some((3, String::from("not imported"))),
        "a second reply replaced the first"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn the_drawer_s_club_link_filters_the_table_to_that_club_and_closes(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("club-link");
    let (view, cx) = open(cx, catalog.clone());
    load(&view, cx, roster(6));
    let table = table(&view, cx);
    // Row 1 is uid 1, at FC Porto.
    cx.update(|_, app| table.update(app, |state, cx| state.set_selected_row(1, cx)));
    cx.run_until_parked();
    let link = cx
        .debug_bounds("player-profile-club")
        .expect("the drawer's club link");
    cx.simulate_click(link.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let (club, open, uids) = cx.update(|_, app| {
        let this = view.read(app);
        (
            this.inputs.club.read(app).value().to_string(),
            this.player_profile.is_some(),
            this.visible
                .iter()
                .map(|&index| this.players[index as usize].row.uid)
                .collect::<Vec<_>>(),
        )
    });
    assert_eq!(club, "FC Porto");
    assert!(!open, "the drawer stayed open over the filtered table");
    assert_eq!(uids, vec![1, 3, 5]);
    let _ = std::fs::remove_file(&catalog);
}

#[test]
fn a_saved_filter_count_does_not_read_as_an_active_one() {
    use super::render::players::{ToggleCount, filter_toggle_label};
    assert_eq!(
        filter_toggle_label("More filters", ToggleCount::Active(1)),
        "More filters · 1"
    );
    assert_eq!(
        filter_toggle_label("Saved filters", ToggleCount::Saved(1)),
        "Saved filters (1 saved)"
    );
    assert_eq!(
        filter_toggle_label("Saved filters", ToggleCount::Saved(0)),
        "Saved filters"
    );
    assert_eq!(
        filter_toggle_label("More filters", ToggleCount::Active(0)),
        "More filters"
    );
}

// Inspect the asset requested by the mounted table; fetching it for the first
// time here would mean the table never asked GPUI to draw it.
fn table_image_loaded(cx: &mut VisualTestContext, path: &std::path::Path) -> bool {
    use futures::FutureExt;
    cx.run_until_parked();
    cx.update(|_, app| {
        let (asset, first) = app.fetch_asset::<gpui::ImgResourceLoader>(&path.to_path_buf().into());
        assert!(!first, "the table never requested this asset");
        asset
            .now_or_never()
            .expect("the asset has not settled")
            .is_ok()
    })
}

#[gpui::test]
fn rescan_retries_a_repaired_portrait_at_the_same_path(app: &mut TestAppContext) {
    use super::Worker;
    let dir = scratch_catalog("repaired-portrait");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("face.png");
    std::fs::write(&path, b"broken").unwrap();
    std::fs::write(
        dir.join("config.xml"),
        r#"<list><record from="face" to="graphics/pictures/person/5000/portrait"/></list>"#,
    )
    .unwrap();
    let (view, cx) = open(app, scratch_catalog("repair-test"));
    let mut player = row(7, "Example Player", (22, "Club 1"), 24);
    player.unique_id = Some(5000);
    load(&view, cx, vec![player]);
    let rescan = |cx: &mut VisualTestContext| {
        let gfx = crate::graphics::Graphics::from_roots(std::slice::from_ref(&dir));
        cx.update(|_, app| {
            view.update(app, |t, cx| {
                t.graphics_scan += 1;
                t.apply(vec![Worker::Graphics(t.graphics_scan, gfx)], cx)
            })
        });
        table_image_loaded(cx, &path)
    };
    assert!(!rescan(cx));
    image::RgbaImage::from_pixel(32, 32, image::Rgba([50, 145, 194, 255]))
        .save(&path)
        .unwrap();
    assert!(rescan(cx));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn broken_small_crest_uses_only_its_own_public_logo_after_a_late_scan(app: &mut TestAppContext) {
    use super::Worker;
    use crate::graphics::Graphics;
    let dir = scratch_catalog("icon-priority");
    std::fs::create_dir_all(&dir).unwrap();
    let logo = dir.join("logo.png");
    image::RgbaImage::from_pixel(32, 32, image::Rgba([150, 50, 45, 255]))
        .save(&logo)
        .unwrap();
    std::fs::write(dir.join("icon.png"), b"broken").unwrap();
    std::fs::write(dir.join("unrelated.png"), b"wrong club").unwrap();
    std::fs::write(
        dir.join("config.xml"),
        r#"<list>
            <record from="icon" to="graphics/pictures/club/654/icon"/>
            <record from="logo" to="graphics/pictures/club/654/logo"/>
            <record from="unrelated" to="graphics/pictures/club/22/logo"/>
        </list>"#,
    )
    .unwrap();
    let (view, cx) = open(app, scratch_catalog("icon-test"));
    load(
        &view,
        cx,
        vec![row(7, "Example Player", (22, "Club 1"), 24)],
    );
    let clubs = Worker::CatalogRows(
        fm_store::View::Clubs,
        17,
        fm_store::CatalogTable {
            headers: &["Name", "Short name", "Nation id", "Reputation"],
            rows: vec![fm_store::CatalogRow {
                uid: 22,
                unique_id: Some(654),
                club_uid: Some(22),
                cells: vec![Some("Club 1".into()), None, None, None],
            }],
        },
        1.,
    );
    let pack = Graphics::from_roots(std::slice::from_ref(&dir));
    cx.update(|_, app| {
        view.update(app, |t, cx| {
            t.graphics_scan += 1;
            t.apply(vec![clubs, Worker::Graphics(t.graphics_scan, pack)], cx);
            t.apply(
                vec![Worker::Graphics(t.graphics_scan - 1, Graphics::default())],
                cx,
            );
            assert!(t.graphics_ready);
            assert_eq!(t.graphics.club(22), Some(logo.as_path()));
        })
    });
    assert!(!table_image_loaded(cx, &dir.join("icon.png")));
    // Let GPUI draw the frame that observes the asynchronous decode error.
    cx.update(|_, app| view.update(app, |_, cx| cx.notify()));
    assert!(table_image_loaded(cx, &logo));
    std::fs::remove_dir_all(dir).unwrap();
}
