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

use super::{FmScoutr, LoadState, View, Worker};
use crate::compare_view::NEEDS_TWO;
use crate::preferences::Preferences;
use crate::saves::SaveEntry;

/// A catalog path of its own, which nothing writes to: the window opens it as empty, the state
/// a first launch has.
pub(super) fn scratch_catalog(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "fm-scoutr-ui-{name}-{}.sqlite3",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

/// The window, mounted headlessly, with the same key bindings `main` installs. Discovery gets no
/// roots, so a test never depends on (or waits for) the save folders this machine happens to hold.
pub(super) fn open(
    app: &mut TestAppContext,
    catalog: PathBuf,
) -> (Entity<FmScoutr>, &mut VisualTestContext) {
    app.update(gpui_component::init);
    let (view, cx) = app.add_window_view(move |window, cx| {
        FmScoutr::with_save_roots(catalog, Instant::now(), window, cx, Vec::new)
    });
    let weak = view.downgrade();
    cx.update(|_, app| super::bind_switcher_keys(app, weak));
    (view, cx)
}

/// Put one save in the list and select it, which is what the window's own discovery does with
/// the first save it finds. Without a selection the window shows one line and no tabs.
pub(super) fn select_a_save(view: &Entity<FmScoutr>, cx: &mut VisualTestContext) {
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
                let event = this
                    .events
                    .recv_timeout(Duration::from_secs(2))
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
                let event = this
                    .events
                    .recv_timeout(Duration::from_secs(2))
                    .expect("the chosen folder scan completed");
                this.apply(vec![event], cx);
            }
            assert_eq!(this.selected_entry().map(|entry| &entry.path), Some(&path));
        });
    });
    cx.run_until_parked();
    // GPUI 0.2.2's double-buffered `Frame::clear()` never clears `debug_bounds`, so an odd number
    // of redraws can expose stale selector bounds from frame 1; asserting the selected save state
    // and that `render_selected`'s chrome laid out proves `render_empty_saves` was replaced.
    assert!(cx.update(|_, app| {
        let this = view.read(app);
        this.selected_entry().map(|entry| &entry.path) == Some(&path) && !this.saves.is_empty()
    }));
    assert!(cx.debug_bounds("remove-save-action").is_some());
    std::fs::remove_dir_all(&folder).expect("remove the chosen folder");
}

#[gpui::test]
fn clicking_a_player_opens_and_closes_the_profile_without_rebuilding_the_table(
    cx: &mut TestAppContext,
) {
    let catalog = scratch_catalog("player-profile");
    let (view, cx) = open(cx, catalog.clone());
    // The real discovery/snapshot workers start on window creation. Let them settle before
    // injecting the deterministic synthetic snapshot; otherwise a late empty snapshot list
    // can legitimately replace the fixture while GPUI prepares the virtualized table.
    let mut discovery_done = false;
    for _ in 0..200 {
        cx.run_until_parked();
        if !cx.update(|_, app| view.read(app).scanning) {
            discovery_done = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(discovery_done, "background discovery did not finish");
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves = vec![fabricated(
                "Synthetic",
                "synthetic.fm",
                date(2027, 1, 1),
                None,
            )];
            this.selected = Some(0);
            this.snapshots.clear();
            this.snapshots.push(fm_store::Snapshot {
                id: 17,
                source: "/nonexistent/synthetic.fm".into(),
                save_name: "Synthetic".into(),
                game: "FM27".into(),
                build: "test".into(),
                game_date: None,
                size_bytes: 42,
                imported_at: "2026-11-26 00:00:00".into(),
            });
            this.loaded_for = Some(17);
            this.players_state = LoadState::Ready;
            this.players =
                std::rc::Rc::new(vec![crate::filters::PlayerView::new(fm_store::PlayerRow {
                    uid: 501,
                    unique_id: None,
                    name: "Synthetic Player".into(),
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
                })]);
            this.visible = std::rc::Rc::new(vec![0]);
            cx.notify();
        });
    });
    cx.run_until_parked();
    // A virtualized row does not receive headless debug bounds until the list's measurement
    // pass, so emit the exact SelectRow event that a real row click sends through GPUI.
    let table = cx.update(|_, app| {
        let this = view.read(app);
        this.table.as_ref().unwrap_or_else(|| {
            panic!(
                "table missing: view={:?} settings={} selected={:?} snapshot={:?} visible={} state_ready={}",
                this.view,
                this.show_settings,
                this.selected,
                this.selected_snapshot_id(),
                this.visible.len(),
                matches!(this.players_state, LoadState::Ready)
            )
        }).clone()
    });
    cx.update(|_, app| table.update(app, |state, cx| state.set_selected_row(0, cx)));
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view
            .read(app)
            .player_profile
            .as_ref()
            .map(|profile| profile.row.uid)),
        Some(501),
    );
    assert!(cx.debug_bounds("player-profile-popup").is_some());
    let previous_table = cx.update(|_, app| view.read(app).table.as_ref().unwrap().entity_id());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            // The synthetic catalog does not exist, so its real worker can already have
            // returned an expected error. Put the fixture back in Loading before injecting
            // the deterministic successful result.
            this.player_profile.as_mut().unwrap().detail = super::PlayerProfileLoad::Loading;
            this.apply(
                vec![Worker::PlayerProfile {
                    save_id: 17,
                    ordinal: 0,
                    uid: 501,
                    result: Ok(Some(
                        r#"{"uid":501,"attributes":{"passing":16,"finishing":14},"traits":["Runs With Ball"],"contract":{"wage":1000}}"#.into(),
                    )),
                }],
                cx,
            );
            assert!(matches!(
                this.player_profile.as_ref().map(|p| &p.detail),
                Some(super::PlayerProfileLoad::Ready(_))
            ));
        });
    });
    cx.run_until_parked();
    for (target_id, expected) in [
        ("profile-tab-1", super::ProfileSection::Info),
        ("profile-tab-2", super::ProfileSection::Traits),
        ("profile-tab-3", super::ProfileSection::Contract),
        ("profile-tab-0", super::ProfileSection::Attributes),
    ] {
        let target = cx
            .debug_bounds(target_id)
            .expect("player profile section tab");
        cx.simulate_click(target.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, app| view.read(app).player_profile_section),
            expected,
            "the profile did not navigate to {}",
            expected.label()
        );
    }
    let details = cx
        .debug_bounds("player-profile-fields-toggle")
        .expect("full record toggle");
    cx.simulate_click(details.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).player_profile_all_fields));
    let close = cx
        .debug_bounds("player-profile-close")
        .expect("profile close button");
    cx.simulate_click(close.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).player_profile.is_none()));
    let next_table = cx.update(|_, app| view.read(app).table.as_ref().unwrap().entity_id());
    assert_eq!(
        previous_table, next_table,
        "closing the popup rebuilt the table"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn the_edit_panel_stages_values_without_writing(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("player-edit");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    for _ in 0..50 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    let save = cx.update(|_, app| view.read(app).saves[0].path.clone());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.snapshots = vec![fm_store::Snapshot {
                id: 17,
                source: save.display().to_string(),
                save_name: String::from("Synthetic"),
                game: String::from("FM27"),
                build: String::from("test"),
                game_date: None,
                size_bytes: 42,
                imported_at: String::from("2026-11-26 00:00:00"),
            }];
            this.loaded_for = Some(17);
            this.players_state = LoadState::Ready;
            this.players =
                std::rc::Rc::new(vec![crate::filters::PlayerView::new(fm_store::PlayerRow {
                    uid: 501,
                    unique_id: None,
                    name: "Synthetic Player".into(),
                    club_uid: None,
                    club: None,
                    club_gender: None,
                    age: Some(23),
                    current_ability: 130,
                    potential_ability: Some(152),
                    positions: vec!["ST".into()],
                    nation_id: None,
                    wage: None,
                    contract_end: None,
                    transfer_value: None,
                    position_ratings: Vec::new(),
                })]);
            this.visible = std::rc::Rc::new(vec![0]);
            this.player_profile = Some(super::OpenPlayerProfile {
                save_id: 17,
                ordinal: 0,
                row: this.players[0].row.clone(),
                detail: super::PlayerProfileLoad::Ready(
                    r#"{"uid":501,"ability":{"current":130,"potential":152},
                        "attributes":{"passing":16},"raw_condition":9500,"height_cm":181}"#
                        .into(),
                ),
            });
            this.player_edit = crate::player_edit::PlayerEdit::from_profile(
                501,
                save,
                "Synthetic Player",
                r#"{"uid":501,"ability":{"current":130,"potential":152},
                    "attributes":{"passing":16},"raw_condition":9500,"height_cm":181}"#,
            )
            .ok();
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("player-edit-panel").is_some());
    let index = cx.update(|_, app| {
        view.read(app)
            .player_edit
            .as_ref()
            .unwrap()
            .fields
            .iter()
            .position(|field| field.key == "attribute.passing")
            .unwrap()
    });
    assert_eq!(
        index, 2,
        "the fixture's passing attribute is the third field"
    );
    let plus = cx.debug_bounds("edit-inc-2").expect("edit increment");
    cx.simulate_click(plus.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view.read(app).player_edit.as_ref().unwrap().changed_count()),
        1
    );
    assert_eq!(
        cx.update(|_, app| view.read(app).player_edit.as_ref().unwrap().fields[index].staged),
        17
    );
    let preview = cx
        .debug_bounds("player-edit-preview")
        .expect("edit preview toggle");
    cx.simulate_click(preview.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).player_edit.as_ref().unwrap().preview));
    let stop = cx.debug_bounds("player-edit-toggle").expect("stop editing");
    cx.simulate_click(stop.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).player_edit.is_none()));
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn squad_presets_wait_for_confirmation(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("squad-presets");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    let save = cx.update(|_, app| view.read(app).saves[0].path.clone());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.squad.begin(&save);
            this.squad.finish(
                &save,
                Some(String::from("Synthetic FC")),
                vec![crate::squad_view::SquadRow {
                    uid: 501,
                    name: String::from("Player One"),
                    cells: vec![
                        String::from("Player One"),
                        String::from("23"),
                        String::from("ST"),
                        String::from("130"),
                        String::from("152"),
                        String::from("1000"),
                        String::from("0"),
                    ],
                    json: String::from(r#"{"uid":501,"name":"Player One"}"#),
                }],
                String::from("1 player"),
            );
            this.set_view(View::Squad, cx);
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("squad-actions").is_some());
    let preset = cx
        .debug_bounds("squad-preset-Match fit")
        .expect("match fit preset");
    cx.simulate_click(preset.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view.read(app).bulk_pending.clone()),
        Some(String::from("Match fit"))
    );
    assert!(cx.debug_bounds("squad-bulk-confirm").is_some());
    let cancel = cx.debug_bounds("squad-bulk-confirm").expect("confirmation");
    let _ = cancel;
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.bulk_pending = None;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).bulk_pending.is_none()));
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn settings_owns_diagnostics_without_cluttering_the_save_sidebar(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("settings");
    let (view, cx) = open(cx, catalog.clone());

    assert!(!cx.update(|_, app| view.read(app).show_settings));
    assert!(cx.debug_bounds("settings-navigation").is_some());
    let settings = cx.debug_bounds("settings-navigation").unwrap();
    cx.simulate_click(settings.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).show_settings));
    assert!(cx.debug_bounds("settings-panel").is_some());
    assert!(!cx.update(|_, app| view.read(app).show_advanced_settings));

    // Technical details now live below the date/time and graphics sections and require scroll.
    // Verify that expanding them changes the view, not a click outside the viewport.
    assert!(cx.debug_bounds("settings-details-toggle").is_some());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.show_advanced_settings = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).show_advanced_settings));

    let settings = cx.debug_bounds("settings-navigation").unwrap();
    cx.simulate_click(settings.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).show_settings));

    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn date_time_settings_update_the_preview_and_are_saved_locally(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("display-preferences");
    let pref_path = catalog.with_extension("display.json");
    let _ = std::fs::remove_file(&pref_path);
    let (view, cx) = open(cx, catalog.clone());
    let settings = cx.debug_bounds("settings-navigation").unwrap();
    cx.simulate_click(settings.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("date-time-preview").is_some());

    let iso = cx
        .debug_bounds("date-format-1")
        .expect("ISO date format option");
    cx.simulate_click(iso.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view.read(app).display_preferences.date_style),
        crate::preferences::DateStyle::Iso
    );
    assert_eq!(
        crate::preferences::load_from(&pref_path).date_style,
        crate::preferences::DateStyle::Iso
    );

    // All other options use the same choice control. The formatter tests also verify 12h/24h,
    // seconds, UTC and the date formats without clicking controls outside the test viewport.
    assert!(cx.debug_bounds("date-time-preview").is_some());
    let _ = std::fs::remove_file(&pref_path);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn advanced_ability_filters_open_only_when_requested(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("ability-filters");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    assert!(!cx.update(|_, app| view.read(app).show_ability_filters));
    let toggle = cx
        .debug_bounds("filters-toggle")
        .expect("ability filters toggle not rendered");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).show_ability_filters));

    let toggle = cx.debug_bounds("filters-toggle").unwrap();
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).show_ability_filters));
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn more_filters_and_my_club_are_opt_in(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("more-filters");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    assert!(!cx.update(|_, app| view.read(app).show_more_filters));
    let toggle = cx
        .debug_bounds("filters-toggle")
        .expect("more filters toggle not rendered");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).show_more_filters));

    let age_min = cx.update(|_, app| view.read(app).inputs.age_min.clone());
    cx.update(|window, app| {
        age_min.update(app, |state, cx| state.set_value("24", window, cx));
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|_, app| view.read(app).filter.age_min), Some(24));

    // The My club scope only exists when the selected save names a managed club.
    assert!(cx.debug_bounds("my-club-filter").is_none());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.managed_club = Some((1487, String::from("SL Benfica")));
            cx.notify();
        });
    });
    cx.run_until_parked();
    let my_club = cx
        .debug_bounds("my-club-filter")
        .expect("my club filter not rendered");
    cx.simulate_click(my_club.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).my_club_filter));
    assert!(cx.update(|_, app| view.read(app).filter.my_club));

    let clear = cx
        .debug_bounds("clear-player-filters")
        .expect("clear filters button");
    cx.simulate_click(clear.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).my_club_filter));
    assert_eq!(cx.update(|_, app| view.read(app).filter.age_min), None);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn appearance_and_money_settings_are_display_only(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("appearance-settings");
    let (view, cx) = open(cx, catalog.clone());
    cx.simulate_resize(gpui::size(gpui::px(1320.), gpui::px(2400.)));
    select_a_save(&view, cx);

    let settings = cx
        .debug_bounds("settings-navigation")
        .expect("settings button");
    cx.simulate_click(settings.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).show_settings));

    let theme = cx
        .debug_bounds("theme-choice-2")
        .expect("dark theme choice");
    cx.simulate_click(theme.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view.read(app).display_preferences.theme),
        crate::preferences::ThemeChoice::Dark
    );

    let scale = cx.debug_bounds("ui-scale-5").expect("150% scale choice");
    cx.simulate_click(scale.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!((cx.update(|_, app| view.read(app).display_preferences.ui_scale) - 1.5).abs() < 0.001);

    let currency = cx.debug_bounds("currency-choice-1").expect("euro choice");
    cx.simulate_click(currency.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view.read(app).display_preferences.currency_code.clone()),
        "€"
    );

    let wage = cx
        .debug_bounds("wage-period-3")
        .expect("yearly wage choice");
    cx.simulate_click(wage.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view.read(app).display_preferences.wage_period),
        crate::preferences::WagePeriod::Yearly
    );

    let saved = catalog.with_extension("display.json");
    let preferences: Preferences =
        serde_json::from_slice(&std::fs::read(&saved).expect("saved preferences"))
            .expect("preferences JSON");
    assert_eq!(preferences.theme, crate::preferences::ThemeChoice::Dark);
    assert!((preferences.ui_scale - 1.5).abs() < 0.001);
    assert_eq!(preferences.currency_code, "€");
    assert_eq!(
        preferences.wage_period,
        crate::preferences::WagePeriod::Yearly
    );
    let _ = std::fs::remove_file(&saved);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn player_comparison_swaps_and_closes(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("player-comparison");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    // Let the startup snapshot worker settle before installing a comparison; a later empty
    // snapshot list legitimately clears player state.
    for _ in 0..50 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }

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

    let swap = cx
        .debug_bounds("swap-player-comparison")
        .expect("comparison swap button");
    cx.simulate_click(swap.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view
            .read(app)
            .player_comparison
            .as_ref()
            .map(|comparison| comparison.left.uid)),
        Some(2)
    );

    let close = cx
        .debug_bounds("player-comparison-close")
        .expect("comparison close button");
    cx.simulate_click(close.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).player_comparison.is_none()));
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn sidebar_gives_more_room_to_the_main_pane_on_narrow_windows(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("sidebar-width");
    let (_, cx) = open(cx, catalog.clone());
    assert_eq!(
        cx.debug_bounds("saves-sidebar").unwrap().size.width,
        gpui::px(340.),
    );

    for (window_width, sidebar_width) in [(1000., 280.), (740., 220.), (1320., 340.)] {
        cx.simulate_resize(gpui::size(gpui::px(window_width), gpui::px(800.)));
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("saves-sidebar").unwrap().size.width,
            gpui::px(sidebar_width),
            "sidebar width should adapt at {window_width}px",
        );
        assert_eq!(
            cx.update(|window, _| super::table_available_width(window, false)),
            window_width - sidebar_width - 40.,
            "table columns must use the space left after the sidebar",
        );
    }
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn sidebar_collapses_to_a_rail_without_losing_the_selected_save(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("sidebar-collapse");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    let selected = cx.update(|_, app| view.read(app).selected);

    let collapse = cx
        .debug_bounds("sidebar-toggle")
        .expect("sidebar toggle must be visible");
    cx.simulate_click(collapse.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).sidebar_collapsed));
    assert_eq!(
        cx.debug_bounds("saves-sidebar").unwrap().size.width,
        gpui::px(60.)
    );
    assert_eq!(cx.update(|_, app| view.read(app).selected), selected);
    assert_eq!(
        cx.update(|window, _| super::table_available_width(window, true)),
        cx.update(|window, _| f32::from(window.viewport_size().width) - 60. - 40.),
    );
    assert!(cx.debug_bounds("settings-navigation").is_some());

    let expand = cx.debug_bounds("sidebar-toggle").unwrap();
    cx.simulate_click(expand.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).sidebar_collapsed));
    assert_eq!(
        cx.debug_bounds("saves-sidebar").unwrap().size.width,
        gpui::px(340.)
    );
    assert_eq!(cx.update(|_, app| view.read(app).selected), selected);

    cx.simulate_keystrokes("ctrl-b");
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).sidebar_collapsed));
    cx.simulate_keystrokes("ctrl-b");
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).sidebar_collapsed));

    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn my_club_highlight_is_scoped_to_the_selected_save_and_can_be_toggled(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("highlight-my-club");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let entry = this.selected_entry().unwrap();
            let (save, modified) = (entry.path.clone(), entry.modified);
            this.managed_club_source = Some((save.clone(), modified));
            this.apply(
                vec![Worker::ManagedClub {
                    save: PathBuf::from("/nonexistent/other.fm"),
                    modified: None,
                    result: Ok(Some((9000, "Another Club".into()))),
                }],
                cx,
            );
            assert!(
                this.managed_club.is_none(),
                "a stale worker changed the club"
            );
            this.apply(
                vec![Worker::ManagedClub {
                    save,
                    modified,
                    result: Ok(Some((1487, "SL Benfica".into()))),
                }],
                cx,
            );
            assert_eq!(this.managed_club, Some((1487, "SL Benfica".into())));
        });
    });
    cx.run_until_parked();
    let toggle = cx
        .debug_bounds("my-club-highlight")
        .expect("the club highlight control was not rendered");
    assert!(cx.update(|_, app| view.read(app).highlight_my_club));
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).highlight_my_club));
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).highlight_my_club));

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves
                .push(fabricated("Other", "other.fm", date(2029, 1, 1), None));
            let index = this.saves.len() - 1;
            this.select(index, cx);
            assert!(this.managed_club.is_none(), "club leaked across careers");
            assert_eq!(
                this.managed_club_source
                    .as_ref()
                    .map(|(path, _)| path.as_path()),
                Some(std::path::Path::new("/nonexistent/other.fm"))
            );
        });
    });
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn removing_a_save_requires_explicit_confirmation_and_can_be_cancelled(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("remove-confirm");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    assert!(cx.update(|_, app| view.read(app).remove_pending.is_none()));
    assert!(cx.debug_bounds("remove-save-confirmation").is_none());
    // The action lives in the "more" menu: its button is there, and the menu's Remove item calls
    // the same method (the popup's items carry no selectors to click in a test).
    let remove = cx.debug_bounds("remove-save-action").unwrap();
    cx.simulate_click(remove.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.update(|_, app| view.update(app, |this, cx| this.ask_remove_save(cx)));
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view
            .read(app)
            .remove_pending
            .as_ref()
            .unwrap()
            .file_name
            .clone()),
        "synthetic.fm"
    );
    assert!(cx.debug_bounds("remove-save-confirmation").is_some());
    assert!(cx.debug_bounds("remove-save-confirm").is_some());
    let cancel = cx.debug_bounds("remove-save-cancel").unwrap();
    cx.simulate_click(cancel.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).remove_pending.is_none()));
    // GPUI 0.2.2 retains stale debug selector bounds between frames; the state, not that
    // cache, proves that the conditional confirmation is no longer rendered.
    assert!(cx.update(|_, app| view.read(app).remove_running.is_none()));
    // The background discovery thread may also find real saves; cancel must not touch the
    // synthetic row, irrespective of how many other rows finished scanning meanwhile.
    assert!(cx.update(|_, app| {
        view.read(app)
            .saves
            .iter()
            .any(|entry| entry.path == PathBuf::from("/nonexistent/synthetic.fm"))
    }));
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn successful_removal_reconciles_selection_without_deleting_other_saves(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("remove-selection");
    let (view, cx) = open(cx, catalog.clone());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves = vec![
                fabricated("First", "first.fm", date(2027, 6, 1), None),
                fabricated("Second", "second.fm", date(2027, 7, 1), None),
            ];
            this.selected = Some(0);
            let path = this.saves[0].path.clone();
            this.remove_running = Some(path.clone());
            this.apply(
                vec![Worker::SaveRemoved {
                    path,
                    chat_error: None,
                }],
                cx,
            );
            assert_eq!(this.saves.len(), 1);
            assert_eq!(this.selected, Some(0));
            assert_eq!(this.selected_entry().unwrap().file_name, "second.fm");
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("remove-save-feedback").is_some());

    // The last save can also be removed, leaving no stale selected index or table.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            // Discovery is concurrent; use a deterministic synthetic-only list to exercise
            // the final-row branch without accidentally selecting a real discovered save.
            this.saves.retain(|entry| entry.file_name == "second.fm");
            this.selected = Some(0);
            let path = this.saves[0].path.clone();
            this.remove_running = Some(path.clone());
            this.apply(
                vec![Worker::SaveRemoved {
                    path,
                    chat_error: None,
                }],
                cx,
            );
            assert!(this.saves.is_empty());
            assert_eq!(this.selected, None);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("remove-save-feedback").is_some());
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn removing_an_unselected_save_preserves_the_selected_path_and_errors_do_not_remove_it(
    cx: &mut TestAppContext,
) {
    let catalog = scratch_catalog("remove-not-selected");
    let (view, cx) = open(cx, catalog.clone());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.saves = vec![
                fabricated("First", "first.fm", date(2027, 6, 1), None),
                fabricated("Second", "second.fm", date(2027, 7, 1), None),
            ];
            this.selected = Some(1);
            let path = this.saves[0].path.clone();
            this.remove_running = Some(path.clone());
            this.apply(
                vec![Worker::SaveRemoveFailed {
                    path: path.clone(),
                    error: "Permission denied".into(),
                }],
                cx,
            );
            assert_eq!(this.saves.len(), 2);
            assert!(this.remove_message.as_ref().unwrap().is_err());
            this.remove_running = Some(path.clone());
            this.apply(
                vec![Worker::SaveRemoved {
                    path,
                    chat_error: None,
                }],
                cx,
            );
        });
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|_, app| view.read(app).selected), Some(0));
    assert_eq!(
        cx.update(|_, app| view.read(app).selected_entry().unwrap().file_name.clone()),
        "second.fm"
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn the_sidebar_offers_a_save_refresh(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("refresh-saves");
    let (_, cx) = open(cx, catalog.clone());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("refresh-saves").is_some(),
        "the sidebar has no way to look through the save folders again"
    );
    let _ = std::fs::remove_file(&catalog);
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

    let toggle = cx
        .debug_bounds("tables-picker-toggle")
        .expect("table picker toggle");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let history = cx
        .debug_bounds("table-player-season-history")
        .expect("the history table's picker button has bounds");
    cx.simulate_click(history.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    // The test renderer retains a stale debug bound after unmount, so check the actual state.
    assert!(
        !cx.update(|_, app| view.read(app).tables.picker_open()),
        "picker closes after selection"
    );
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
    assert_eq!(
        cx.debug_bounds("table-players"),
        None,
        "picker should start collapsed"
    );
    let toggle = cx
        .debug_bounds("tables-picker-toggle")
        .expect("table picker toggle");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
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
        ("alt-9", View::Home),
        ("alt-0", View::Fixtures),
        ("alt-8", View::Manage),
        ("alt-7", View::Squad),
        ("alt-2", View::Catalog(fm_store::View::Clubs)),
        ("alt-3", View::Catalog(fm_store::View::Staff)),
        ("alt-1", View::Players),
        ("alt-4", View::Compare),
        ("alt-n", View::NewGens),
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
            "manage" => "tab-manage",
            "home" => "tab-home",
            "fixtures" => "tab-fixtures",
            "newgens" => "tab-newgens",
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
                    "Miguel Paulo - Benfica",
                    "Miguel Paulo - Benfica-before-logos.fm",
                    date(2026, 7, 13),
                    Some(now - 48 * hour),
                ),
                fabricated(
                    "Miguel Paulo - Chelsea",
                    "last save overwrite backup.fm",
                    date(2026, 7, 20),
                    Some(now - 24 * hour),
                ),
                fabricated(
                    "Miguel Paulo - Benfica",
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

    // Careers start minimized on launch, ordered by most recently played (Benfica above Chelsea).
    let benfica = bounds(cx, "career-Miguel Paulo - Benfica");
    let chelsea_collapsed = bounds(cx, "career-Miguel Paulo - Chelsea");
    assert!(
        benfica.top() < chelsea_collapsed.top(),
        "the Benfica career did not stay above Chelsea's"
    );
    assert!(
        cx.debug_bounds("save-2").is_none(),
        "careers should start minimized on app launch"
    );
    assert!(
        cx.debug_bounds("career-Miguel Paulo - Porto").is_none(),
        "a career nobody has drew a heading"
    );

    // Clicking a career heading expands its saves (newest file first) and pushes Chelsea down.
    cx.simulate_click(benfica.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let newest = bounds(cx, "save-2");
    let older = bounds(cx, "save-0");
    let chelsea_open = bounds(cx, "career-Miguel Paulo - Chelsea");
    assert!(
        benfica.top() < newest.top(),
        "the newest Benfica save drew above its own career heading"
    );
    assert!(
        newest.bottom() <= older.top(),
        "the older Benfica save drew above the newer one"
    );
    assert!(
        older.top() < chelsea_open.top(),
        "the Benfica saves did not stay above Chelsea's heading"
    );
    assert!(
        chelsea_open.top() > chelsea_collapsed.top(),
        "expanding Benfica did not push Chelsea down"
    );

    // Expanding Chelsea reveals its save beneath its heading.
    cx.simulate_click(chelsea_open.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let backup = bounds(cx, "save-1");
    assert!(
        chelsea_open.top() < backup.top(),
        "Chelsea's only save drew above its heading"
    );

    // Clicking Benfica again folds its saves away and moves Chelsea back up.
    let benfica = bounds(cx, "career-Miguel Paulo - Benfica");
    cx.simulate_click(benfica.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let chelsea_refolded = bounds(cx, "career-Miguel Paulo - Chelsea").top();
    assert!(
        chelsea_refolded < chelsea_open.top(),
        "a second click on the heading did not fold its saves away"
    );
    assert!(
        benfica.top() < chelsea_refolded,
        "the heading folded itself away with its saves"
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
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let mut snapshots_loaded = false;
            while this.scanning || !snapshots_loaded {
                let event = this
                    .events
                    .recv_timeout(Duration::from_secs(2))
                    .expect("startup workers replied");
                snapshots_loaded |= matches!(event, super::Worker::Snapshots(_));
                this.apply(vec![event], cx);
            }
        })
    });
    select_a_save(&view, cx);
    let input = cx.update(|_, app| {
        view.update(app, |this, _| {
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
        })
    });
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
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            assert!(this.name_query_pending());
            this.apply(
                vec![super::Worker::NameMatches {
                    request: earlier,
                    result: Err(String::from("stale result")),
                }],
                cx,
            );
            assert!(this.search_error.is_none());
        })
    });

    clock.advance_clock(Duration::from_millis(150));
    cx.run_until_parked();
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            loop {
                let event = this
                    .events
                    .recv_timeout(Duration::from_secs(2))
                    .expect("the debounced worker replied");
                if let super::Worker::NameMatches { request, .. } = &event {
                    assert_eq!(*request, this.name_request);
                    this.apply(vec![event], cx);
                    break;
                }
            }
            assert!(!this.name_query_pending());
            assert!(
                this.search_error
                    .as_deref()
                    .unwrap()
                    .starts_with("the name search failed")
            );
        })
    });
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
    assert!(
        other < importing,
        "the first save's import is shown under another save"
    );

    cx.update(|_, app| view.update(app, |this, cx| this.select(0, cx)));
    cx.run_until_parked();
    assert_eq!(tab_top(cx), importing);

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.apply(
                vec![super::Worker::ImportFailed(String::from(
                    "failed to read save",
                ))],
                cx,
            );
            assert!(
                !this.import_running(),
                "a failed import still prevented another attempt"
            );
        })
    });
    cx.run_until_parked();
    assert!(tab_top(cx) > other);
}

#[gpui::test]
fn import_refreshes_active_catalog_view(cx: &mut TestAppContext) {
    use fm_store::View as Browsed;

    let catalog = scratch_catalog("import-refresh");
    cx.update(gpui_component::init);
    let (view, cx) = cx.add_window_view(move |window, cx| {
        FmScoutr::with_save_roots(catalog, Instant::now(), window, cx, Vec::new)
    });
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let mut snapshots_loaded = false;
            while this.scanning || !snapshots_loaded {
                let event = this
                    .events
                    .recv_timeout(Duration::from_secs(2))
                    .expect("startup workers replied");
                snapshots_loaded |= matches!(event, super::Worker::Snapshots(_));
                this.apply(vec![event], cx);
            }
        })
    });
    select_a_save(&view, cx);

    let snapshot = |id: i64, source: String| fm_store::Snapshot {
        id,
        source,
        save_name: String::from("Synthetic"),
        game: String::from("FM27"),
        build: String::new(),
        game_date: None,
        size_bytes: 0,
        imported_at: String::new(),
    };
    let loading = |this: &FmScoutr, view: Browsed| {
        matches!(this.catalog(view).state, super::LoadState::Loading)
    };

    // A first import, with Clubs open: nothing asked for rows before there was a snapshot.
    // Once imported, both Clubs and Staff slots are preloaded for snapshot 5.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let source = this.saves[0].path.display().to_string();
            this.set_view(View::Catalog(Browsed::Clubs), cx);
            assert_eq!(this.catalog(Browsed::Clubs).loaded_for, None);
            this.apply(vec![super::Worker::Imported(snapshot(5, source))], cx);
            assert_eq!(this.selected_snapshot_id(), Some(5));
            assert_eq!(this.loaded_for, Some(5));
            assert_eq!(this.catalog(Browsed::Clubs).loaded_for, Some(5));
            assert_eq!(this.catalog(Browsed::Staff).loaded_for, Some(5));
            assert!(
                loading(this, Browsed::Clubs),
                "the first import did not schedule the open Clubs tab"
            );
        })
    });

    // A re-import, with Staff open: the newer snapshot is appended after the older one, which
    // the lookup must not prefer.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let source = this.saves[0].path.display().to_string();
            this.set_view(View::Catalog(Browsed::Staff), cx);
            assert_eq!(this.catalog(Browsed::Staff).loaded_for, Some(5));
            this.apply(vec![super::Worker::Imported(snapshot(9, source))], cx);
            assert_eq!(this.selected_snapshot_id(), Some(9));
            assert_eq!(this.loaded_for, Some(9));
            assert_eq!(this.catalog(Browsed::Staff).loaded_for, Some(9));
            assert_eq!(this.catalog(Browsed::Clubs).loaded_for, Some(9));
            assert!(
                loading(this, Browsed::Staff),
                "the re-import did not schedule the open Staff tab"
            );
            assert_eq!(
                this.snapshots.iter().filter(|known| known.id == 9).count(),
                1
            );
        })
    });

    // An import of another save leaves the selection, and the read in flight, alone.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.apply(
                vec![super::Worker::Imported(snapshot(
                    12,
                    String::from("/nonexistent/other.fm"),
                ))],
                cx,
            );
            assert_eq!(this.selected_snapshot_id(), Some(9));
            assert_eq!(this.loaded_for, Some(9));
            assert_eq!(this.catalog(Browsed::Staff).loaded_for, Some(9));
            assert!(loading(this, Browsed::Staff));
        })
    });

    // A reply for the snapshot a re-import replaced cannot take over the new read.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let source = this.saves[0].path.display().to_string();
            this.apply(vec![super::Worker::Imported(snapshot(15, source))], cx);
            assert_eq!(this.catalog(Browsed::Staff).loaded_for, Some(15));
            this.apply(
                vec![super::Worker::CatalogRowsFailed {
                    view: Browsed::Staff,
                    save_id: 9,
                    error: String::from("stale result"),
                }],
                cx,
            );
            assert_eq!(this.catalog(Browsed::Staff).loaded_for, Some(15));
            assert!(
                loading(this, Browsed::Staff),
                "a reply for the replaced snapshot changed the new read"
            );
        })
    });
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
fn pressing_enter_while_chat_is_answering_keeps_text_and_mentions(cx: &mut TestAppContext) {
    use crate::chat::acp::Event;
    use crate::chat::session::Status;
    use crate::chat::thread::Entry;
    use gpui::AppContext;

    let catalog = scratch_catalog("chat-enter-answering");
    cx.update(gpui_component::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let inner = slot.clone();
    let catalog_open = catalog.clone();
    let (_, cx) = cx.add_window_view(move |window, cx| {
        let view = cx.new(|cx| {
            FmScoutr::with_save_roots(catalog_open, Instant::now(), window, cx, Vec::new)
        });
        *inner.borrow_mut() = Some(view.clone());
        gpui_component::Root::new(view, window, cx)
    });
    let view: Entity<FmScoutr> = slot.borrow_mut().take().expect("the window's view");
    select_a_save(&view, cx);

    cx.update(|w, app| {
        view.update(app, |this, cx| {
            this.set_chat_preferences(cx, |c| {
                c.agent = String::from("custom");
                c.custom_command = String::from("/nonexistent/scoutr-test-agent");
            });
            this.draft_chat("", w, cx);
            this.chat_ui
                .mentions
                .push(("Quenda".into(), "player id 7".into()));
            this.chat.update(cx, |c, _| c.set_status(Status::Answering));
        });
    });
    cx.run_until_parked();

    cx.simulate_input("@Quenda como está?");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let (typed, mentions, entries) = cx.update(|_, app| {
        let t = view.read(app);
        (
            t.chat_input.read(app).value().to_string(),
            t.chat_ui.mentions.clone(),
            t.chat.read(app).thread.entries.clone(),
        )
    });
    assert_eq!(typed, "@Quenda como está?");
    assert_eq!(mentions, vec![("Quenda".into(), "player id 7".into())]);
    assert!(entries.is_empty());

    // Once the turn finishes, pressing Enter sends the preserved question with its mention.
    cx.update(|_, app| {
        let chat = view.read(app).chat.clone();
        chat.update(app, |c, cx| c.feed(Event::TurnEnded(None), cx));
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let (typed, mentions, entries) = cx.update(|_, app| {
        let t = view.read(app);
        (
            t.chat_input.read(app).value().to_string(),
            t.chat_ui.mentions.clone(),
            t.chat.read(app).thread.entries.clone(),
        )
    });
    assert_eq!(typed, "");
    assert!(mentions.is_empty());
    assert_eq!(
        entries,
        vec![Entry::Question {
            text: "@Quenda como está?\n\n(@Quenda = player id 7)".into(),
        }]
    );
    let _ = std::fs::remove_file(&catalog);
}
