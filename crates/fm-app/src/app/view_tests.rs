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

/// Put a snapshot with one decoded player behind the selected save, the state a finished
/// players read leaves, so the Players tab draws its table.
pub(super) fn with_players(view: &gpui::Entity<super::FmScoutr>, cx: &mut gpui::VisualTestContext) {
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves = vec![crate::saves::SaveEntry {
                path: std::path::PathBuf::from("/nonexistent/synthetic.fm"),
                name: String::from("A career with a long name that wraps in a narrow window"),
                file_name: String::from("synthetic.fm"),
                size_bytes: 148_000_000,
                modified: None,
                info: None,
                error: Some(String::from("fabricated for the test")),
                read_ms: 0.0,
            }];
            this.selected = Some(0);
            let mut first = snapshot(17);
            first.source = String::from("/nonexistent/synthetic.fm");
            this.snapshots = vec![first];
            this.loaded_for = Some(17);
            this.players_state = super::LoadState::Ready;
            let rows = (0..60)
                .map(|uid| {
                    crate::filters::PlayerView::new(fm_store::PlayerRow {
                        uid,
                        unique_id: None,
                        name: format!("Synthetic Player {uid}"),
                        club_uid: Some(1487),
                        club: Some("SL Benfica".into()),
                        club_gender: None,
                        nation_id: None,
                        age: Some(23),
                        current_ability: 130,
                        potential_ability: Some(152),
                        wage: None,
                        contract_end: None,
                        transfer_value: None,
                        positions: vec!["ST".into()],
                        position_ratings: Vec::new(),
                    })
                })
                .collect::<Vec<_>>();
            this.visible = std::rc::Rc::new((0..rows.len() as u32).collect());
            this.players = std::rc::Rc::new(rows);
            cx.notify();
        });
    });
    cx.run_until_parked();
}

/// Redraw a few times, as the window does on the frames after a measurement moved the table.
fn redraw(view: &gpui::Entity<super::FmScoutr>, cx: &mut gpui::VisualTestContext) {
    for _ in 0..3 {
        cx.update(|_, app| view.update(app, |_, cx| cx.notify()));
        cx.run_until_parked();
    }
}

/// The table pane's content ends inside the room the window gives it, so the last rows and the
/// horizontal scrollbar can be reached.
fn assert_table_fits(cx: &mut gpui::VisualTestContext, case: &str) {
    let region = cx
        .debug_bounds("table-pane")
        .expect("the table pane laid out");
    let content = cx
        .debug_bounds("table-pane-content")
        .expect("the table pane's content laid out");
    let window = cx.update(|window, _| window.viewport_size());
    assert!(
        content.bottom() <= region.bottom() + gpui::px(1.),
        "{case}: the pane's content ends at {:?}, below its region's {:?}",
        content.bottom(),
        region.bottom()
    );
    assert!(
        region.bottom() <= window.height,
        "{case}: the pane ends at {:?}, below the window's {:?}",
        region.bottom(),
        window.height
    );
    // The table fills the room rather than stopping short of it.
    assert!(
        content.bottom() >= region.bottom() - gpui::px(2.),
        "{case}: the content stops at {:?}, short of {:?}",
        content.bottom(),
        region.bottom()
    );
}

#[gpui::test]
fn the_players_table_ends_inside_the_window_whatever_sits_above_it(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("table-fit");
    let (view, cx) = open(cx, catalog.clone());
    settle(&view, cx);
    with_players(&view, cx);
    redraw(&view, cx);
    assert!(cx.update(|_, app| view.read(app).table.is_some()));
    assert_table_fits(cx, "default filters");

    for (case, change) in [
        ("ability filters", 0),
        ("more filters", 1),
        ("a filter error line", 2),
    ] {
        cx.update(|_, app| {
            view.update(app, |this, cx| {
                match change {
                    0 => this.show_ability_filters = true,
                    1 => this.show_more_filters = true,
                    _ => {
                        this.filter_error = Some(String::from(
                            "A fabricated error long enough to need its own line under the filters",
                        ))
                    }
                }
                cx.notify();
            })
        });
        redraw(&view, cx);
        assert_table_fits(cx, case);
    }

    // A narrow window wraps the identity and the filter bar onto more lines.
    cx.update(|_, app| {
        view.update(app, |this, _| {
            this.show_ability_filters = false;
            this.show_more_filters = false;
            this.filter_error = None;
        })
    });
    cx.simulate_resize(gpui::size(gpui::px(760.), gpui::px(900.)));
    redraw(&view, cx);
    assert_table_fits(cx, "760 px wide");
    // Larger text takes more lines again.
    cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(900.)));
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.display_preferences.ui_scale = 1.25;
            super::apply_appearance(&this.display_preferences, window, cx);
            cx.notify();
        })
    });
    redraw(&view, cx);
    assert_table_fits(cx, "1100 px wide at 125%");
    // Every filter row open in that window leaves less room than the shortest table: the pane
    // scrolls instead of cutting the table's bottom off below the window.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.show_ability_filters = true;
            this.show_more_filters = true;
            cx.notify();
        })
    });
    redraw(&view, cx);
    let region = cx
        .debug_bounds("table-pane")
        .expect("the table pane laid out");
    let window = cx.update(|window, _| window.viewport_size());
    assert!(region.bottom() <= window.height);
    let _ = std::fs::remove_file(&catalog);
}

fn squad_row(uid: u64, name: &str, age: &str, slot: &str) -> crate::squad_view::SquadRow {
    crate::squad_view::SquadRow {
        uid,
        name: String::from(name),
        cells: vec![
            String::from(name),
            String::from(age),
            String::from("ST"),
            String::from("130"),
            String::from("152"),
            String::from("42422572"),
            String::from(slot),
        ],
        json: format!(r#"{{"uid":{uid},"name":"{name}"}}"#),
    }
}

/// Fill the Squad tab with a fabricated read and open it.
pub(super) fn with_squad(view: &gpui::Entity<super::FmScoutr>, cx: &mut gpui::VisualTestContext) {
    let save = cx.update(|_, app| view.read(app).saves[0].path.clone());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.squad.begin(&save);
            this.squad.finish(
                &save,
                Some(String::from("Synthetic FC")),
                vec![
                    squad_row(1, "Bruno", "31", "0"),
                    squad_row(2, "Ana", "9", "1"),
                    squad_row(3, "Caio", "10", "0"),
                ],
                String::from("3 players"),
            );
            this.set_view(View::Squad, cx);
            cx.notify();
        });
    });
    cx.run_until_parked();
}

#[gpui::test]
fn clicking_a_squad_header_sorts_the_list(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("squad-sort");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    with_squad(&view, cx);
    let order = |cx: &mut gpui::VisualTestContext| cx.update(|_, app| view.read(app).squad.order());
    assert_eq!(order(cx), [0, 1, 2]);
    let age = cx.debug_bounds("squad-sort-1").expect("the Age header");
    cx.simulate_click(age.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    // Ages as numbers: 9, 10, 31.
    assert_eq!(order(cx), [1, 2, 0]);
    // The rows are drawn in that order, top to bottom.
    let top = |cx: &mut gpui::VisualTestContext, index: usize| {
        cx.debug_bounds(match index {
            0 => "squad-row-0",
            1 => "squad-row-1",
            _ => "squad-row-2",
        })
        .expect("a squad row")
        .top()
    };
    assert!(top(cx, 1) < top(cx, 2) && top(cx, 2) < top(cx, 0));
    let age = cx.debug_bounds("squad-sort-1").expect("the Age header");
    cx.simulate_click(age.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(order(cx), [0, 2, 1]);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn the_squad_tab_names_the_step_a_running_preset_has_reached(cx: &mut TestAppContext) {
    use super::worker::{EditTarget, Worker};
    use fm_core::patch::Phase;

    let catalog = scratch_catalog("squad-phase");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    with_squad(&view, cx);
    let save = cx.update(|_, app| view.read(app).saves[0].path.clone());
    let phase = |cx: &mut gpui::VisualTestContext| cx.update(|_, app| view.read(app).bulk_phase);
    let send = |cx: &mut gpui::VisualTestContext, target: EditTarget, phase: Phase| {
        cx.update(|_, app| {
            view.update(app, |this, cx| {
                this.apply(vec![Worker::EditPhase { target, phase }], cx)
            })
        });
        cx.run_until_parked();
    };

    // A phase with nothing running is dropped.
    send(cx, EditTarget::Bulk(save.clone()), Phase::Writing);
    assert_eq!(phase(cx), None);

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.bulk_running = true;
            this.bulk_save = Some(save.clone());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("squad-bulk-phase").is_some());

    send(cx, EditTarget::Bulk(save.clone()), Phase::Verifying);
    assert_eq!(phase(cx), Some(Phase::Verifying));
    // A phase from another save's preset leaves this one's alone.
    send(
        cx,
        EditTarget::Bulk(std::path::PathBuf::from("/elsewhere.fm")),
        Phase::ReadingBack,
    );
    assert_eq!(phase(cx), Some(Phase::Verifying));
    // A player edit's phase is not the preset's.
    send(cx, EditTarget::Player(1), Phase::ReadingBack);
    assert_eq!(phase(cx), Some(Phase::Verifying));
    assert_eq!(cx.update(|_, app| view.read(app).player_edit_phase), None);

    std::fs::remove_file(&catalog).ok();
}

/// Open the Clubs tab on the fabricated save with the rows given, as the catalog read would.
fn with_clubs(
    view: &gpui::Entity<super::FmScoutr>,
    cx: &mut gpui::VisualTestContext,
    rows: Vec<fm_store::CatalogRow>,
) {
    with_catalog(
        view,
        cx,
        fm_store::View::Clubs,
        &["Name", "Short name", "Nation id", "Reputation"],
        rows,
    );
}

fn with_catalog(
    view: &gpui::Entity<super::FmScoutr>,
    cx: &mut gpui::VisualTestContext,
    catalog_view: fm_store::View,
    headers: &'static [&'static str],
    rows: Vec<fm_store::CatalogRow>,
) {
    with_players(view, cx);
    // Set as the catalog read leaves them; the fabricated save has no snapshot to read.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.view = View::Catalog(catalog_view);
            let slot = this.catalog_mut(catalog_view);
            slot.headers = headers;
            slot.visible = std::rc::Rc::new((0..rows.len() as u32).collect());
            slot.rows = std::rc::Rc::new(rows);
            slot.table = None;
            slot.state = super::LoadState::Ready;
            cx.notify();
        })
    });
    redraw(view, cx);
}

#[gpui::test]
fn clicking_a_club_opens_its_profile_and_offers_its_squad(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("club-squad");
    let (view, cx) = open(cx, catalog.clone());
    settle(&view, cx);
    let club = |uid: i64, name: &str| fm_store::CatalogRow {
        uid,
        unique_id: None,
        club_uid: Some(uid),
        cells: vec![
            Some(name.into()),
            None,
            Some("3".into()),
            Some("5000".into()),
        ],
    };
    with_clubs(&view, cx, vec![club(7, "FC Porto"), club(9, "Sporting CP")]);
    let table = cx
        .update(|_, app| view.read(app).catalog(fm_store::View::Clubs).table.clone())
        .expect("the Clubs table drew");
    cx.update(|_, app| {
        table.update(app, |_, cx| {
            cx.emit(gpui_component::table::TableEvent::SelectRow(1))
        })
    });
    cx.run_until_parked();

    let state = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, app| {
            let this = view.read(app);
            (this.view, this.squad.chosen_uid())
        })
    };
    assert_eq!(state(cx), (View::Catalog(fm_store::View::Clubs), None));
    assert_eq!(
        cx.update(|_, app| view.read(app).club_profile.as_ref().map(|p| p.uid)),
        Some(9)
    );
    let squad = cx
        .debug_bounds("club-profile-squad")
        .expect("the club profile offers its squad");
    cx.simulate_click(squad.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(state(cx), (View::Squad, Some(9)));
    // The fabricated save does not open, and that read's failure is the chosen club's.
    assert!(wait_for(cx, |cx| cx
        .update(|_, app| { view.read(app).squad.error().is_some() })));
    let back = cx
        .debug_bounds("squad-own-club")
        .expect("a picked club offers the way back");
    cx.simulate_click(back.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(state(cx), (View::Squad, None));
    // gpui keeps a selector's last bounds once drawn, so the way back is checked in the state
    // the heading draws from rather than by its absence.
    let save = cx.update(|_, app| view.read(app).saves[0].path.clone());
    assert!(cx.update(|_, app| view.read(app).squad.chosen_for(&save).is_none()));

    std::fs::remove_file(&catalog).ok();
}

#[gpui::test]
fn clicking_a_staff_row_opens_a_read_only_profile_that_back_closes(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("staff-profile");
    let (view, cx) = open(cx, catalog.clone());
    settle(&view, cx);
    let staff = |uid: i64, name: &str| fm_store::CatalogRow {
        uid,
        unique_id: None,
        club_uid: None,
        cells: vec![
            Some(name.into()),
            Some("Zeta FC".into()),
            Some("Coach".into()),
            Some("44".into()),
            Some("120".into()),
            Some("140".into()),
        ],
    };
    with_catalog(
        &view,
        cx,
        fm_store::View::Staff,
        &["Name", "Club", "Job", "Age", "CA", "PA"],
        vec![staff(11, "Ana Silva"), staff(12, "Bo Nunes")],
    );
    let table = cx
        .update(|_, app| view.read(app).catalog(fm_store::View::Staff).table.clone())
        .expect("the Staff table drew");
    cx.update(|_, app| {
        table.update(app, |_, cx| {
            cx.emit(gpui_component::table::TableEvent::SelectRow(1))
        })
    });
    cx.run_until_parked();
    let open_uid = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, app| {
            view.read(app)
                .staff_profile
                .as_ref()
                .map(|profile| profile.uid)
        })
    };
    assert_eq!(open_uid(cx), Some(12));
    assert_eq!(
        cx.update(|_, app| view.read(app).view),
        View::Catalog(fm_store::View::Staff),
        "the table stays underneath"
    );
    // The scratch catalog holds no snapshot, so the read fails, and says so in the drawer.
    assert!(wait_for(cx, |cx| cx.update(|_, app| {
        view.read(app)
            .staff_profile
            .as_ref()
            .is_some_and(|profile| {
                matches!(profile.detail, crate::staff_profile::Detail::Failed(_))
            })
    })));
    redraw(&view, cx);
    assert!(cx.debug_bounds("staff-profile-error").is_some());

    // A row that did arrive shows its fields under headings.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let mut profile =
                crate::staff_profile::StaffProfile::opening(17, 12, String::from("Bo Nunes"));
            profile.finish(
                17,
                12,
                Ok(Some(String::from(
                    r#"{"uid":12,"name":"Bo Nunes","nation_id":3,"job":"coach","ability":{"current":120}}"#,
                ))),
            );
            this.staff_profile = Some(profile);
            cx.notify();
        })
    });
    redraw(&view, cx);
    assert!(cx.debug_bounds("staff-profile-fields").is_some());

    let back = cx
        .debug_bounds("staff-profile-close")
        .expect("the drawer offers Back");
    cx.simulate_click(back.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(open_uid(cx), None);
    assert_eq!(
        cx.update(|_, app| view.read(app).view),
        View::Catalog(fm_store::View::Staff)
    );

    std::fs::remove_file(&catalog).ok();
}

#[gpui::test]
fn each_catalog_tab_keeps_its_own_name_search(cx: &mut TestAppContext) {
    use fm_store::View as CatalogView;
    let catalog = scratch_catalog("per-tab-search");
    let (view, cx) = open(cx, catalog.clone());
    settle(&view, cx);
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.set_view(View::Catalog(CatalogView::Clubs), cx)
        })
    });
    let clubs = cx.update(|_, app| {
        view.read(app)
            .inputs
            .catalog_search(CatalogView::Clubs)
            .clone()
    });
    cx.update(|window, app| clubs.update(app, |state, cx| state.set_value("benfica", window, cx)));
    cx.run_until_parked();

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.set_view(View::Catalog(CatalogView::Staff), cx)
        })
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        let this = view.read(app);
        assert!(
            this.inputs
                .catalog_search(CatalogView::Staff)
                .read(app)
                .value()
                .is_empty(),
            "the Clubs query carried into Staff"
        );
        assert!(this.inputs.search.read(app).value().is_empty());
        // An empty Staff query asks for no name search at all.
        assert!(this.name_search.is_none());
    });

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.set_view(View::Catalog(CatalogView::Clubs), cx)
        })
    });
    assert_eq!(
        cx.update(|_, app| clubs.read(app).value().to_string()),
        "benfica",
        "Clubs lost its own query"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn a_resize_keeps_the_selected_save_in_view(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("sidebar-keep-selected");
    let (view, cx) = open(cx, catalog.clone());
    settle(&view, cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            for index in 0..40 {
                this.saves.push(crate::saves::SaveEntry {
                    path: std::path::PathBuf::from(format!("/nonexistent/save-{index}.fm")),
                    name: String::from("Synthetic"),
                    file_name: format!("save-{index}.fm"),
                    size_bytes: 0,
                    modified: None,
                    info: None,
                    error: None,
                    read_ms: 0.0,
                });
            }
            this.expanded_careers.insert(String::from("Synthetic"));
            this.expanded_save_lists.insert(String::from("Synthetic"));
            this.selected = Some(39);
            cx.notify();
        });
    });
    cx.run_until_parked();
    // Scrolled back to the top, so the selected save sits below the fold.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.sidebar_scroll.set_offset(gpui::Point::default());
            cx.notify();
        })
    });
    cx.run_until_parked();
    let selected_bottom = |cx: &mut gpui::VisualTestContext| {
        f32::from(
            cx.debug_bounds("save-39")
                .expect("the selected row")
                .bottom(),
        )
    };
    assert!(
        selected_bottom(cx) > 900.,
        "the test needs the row below the fold"
    );

    // A narrower, shorter window rewraps the list; the selected save comes back into view.
    cx.simulate_resize(gpui::size(gpui::px(760.), gpui::px(600.)));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(
        selected_bottom(cx) <= 600.,
        "the selected save is off screen after a resize: {}",
        selected_bottom(cx)
    );
    let _ = std::fs::remove_file(&catalog);
}
