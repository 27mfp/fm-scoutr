//! Headless GPUI tests for the Manage workspace, live game bridge integration, cross-tab
//! live action jumps, Settings bridge controls and persisted edit-journal undo history.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use super::ui_tests::{open, scratch_catalog, select_a_save};
use super::{FmScoutr, View};
use crate::manage_view::{self, ManageTab};

/// Tests that set the process-wide bridge address override serialize on this lock.
static BRIDGE_LOCK: Mutex<()> = Mutex::new(());

fn start_mock_bridge(mut respond: impl FnMut(&Value) -> Value + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback mock bridge");
    let addr = listener.local_addr().unwrap().to_string();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                break;
            }
            let Ok(req) = serde_json::from_str::<Value>(line.trim()) else {
                break;
            };
            let id = req["id"].as_i64().unwrap_or(1);
            let result = respond(&req);
            let reply = json!({"id": id, "ok": true, "result": result});
            let _ = (&stream).write_all(format!("{reply}\n").as_bytes());
        }
    });
    addr
}

fn drain_workers(
    view: &Entity<FmScoutr>,
    cx: &mut VisualTestContext,
    mut done: impl FnMut(&FmScoutr) -> bool,
) {
    for _ in 0..200 {
        cx.update(|_, app| {
            view.update(app, |this, cx| {
                let pending: Vec<_> = this.events.try_iter().collect();
                if !pending.is_empty() {
                    this.apply(pending, cx);
                }
            });
        });
        cx.run_until_parked();
        if cx.update(|_, app| done(view.read(app))) {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for worker condition");
}

#[gpui::test]
fn manage_opens_without_any_save_selected_and_switches_every_domain(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("manage-standalone");
    let (view, cx) = open(cx, catalog.clone());
    drain_workers(&view, cx, |this| !this.scanning);

    // Sidebar offers Manage Game even when zero saves were discovered.
    let btn = cx
        .debug_bounds("manage-navigation")
        .expect("Manage Game button in sidebar");
    cx.simulate_click(btn.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(cx.update(|_, app| view.read(app).view), View::Manage);
    assert!(cx.debug_bounds("manage-pane").is_some());
    assert!(cx.debug_bounds("manage-live-bar").is_some());
    assert!(cx.debug_bounds("manage-action-list").is_some());
    assert!(cx.debug_bounds("manage-action-form").is_some());

    // Every domain sub-tab lays out and switches cleanly.
    for tab in ManageTab::ALL {
        let selector = match tab {
            ManageTab::Career => "manage-tab-career",
            ManageTab::Inbox => "manage-tab-inbox",
            ManageTab::Tactics => "manage-tab-tactics",
            ManageTab::MatchDay => "manage-tab-match-day",
            ManageTab::Squad => "manage-tab-squad",
            ManageTab::Recruitment => "manage-tab-recruitment",
            ManageTab::Club => "manage-tab-club",
            ManageTab::Staff => "manage-tab-staff",
            ManageTab::Training => "manage-tab-training",
            ManageTab::SaveTools => "manage-tab-save-tools",
            ManageTab::Diagnostics => "manage-tab-diagnostics",
            ManageTab::AllActions => "manage-tab-all-actions",
        };
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, app| view.read(app).manage.tab), tab);
    }

    assert!(cx.debug_bounds("manage-all-search").is_some());
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn manage_form_validates_and_runs_dry_run_preview_with_result_and_history(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("manage-dry-run");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    cx.simulate_keystrokes("alt-8");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, app| view.read(app).view), View::Manage);

    // An invalid mentality fails validation. Formation is optional for mentality-only changes.
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.select_manage_action(
                "game_tactics_set",
                Some(&json!({"mentality": "unknown"})),
                true,
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();

    let preview_btn = cx
        .debug_bounds("manage-preview-action")
        .expect("Preview (Dry Run) button");
    cx.simulate_click(preview_btn.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("manage-form-error").is_some());

    // Fill valid parameters and run dry-run preview.
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.select_manage_action(
                "game_tactics_set",
                Some(&json!({"formation": "4-3-3", "mentality": "attacking"})),
                true,
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();

    let preview_btn = cx
        .debug_bounds("manage-preview-action")
        .expect("Preview button");
    cx.simulate_click(preview_btn.center(), gpui::Modifiers::none());
    drain_workers(&view, cx, |this| {
        this.manage.running_action.is_none()
            && this
                .manage
                .last_run
                .as_ref()
                .is_some_and(|r| r.action_name == "game_tactics_set")
    });

    assert!(cx.debug_bounds("manage-result").is_some());
    assert!(
        cx.debug_bounds("manage-dry-run-banner").is_some(),
        "dry run should show preview banner with Apply Now"
    );
    assert!(cx.debug_bounds("manage-history").is_some());

    // Applying a modified form must leave the previous result and the game untouched.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let form = this.manage.form.as_mut().unwrap();
            form.set_text("mentality", "balanced".into());
            assert!(this.manage.current_preview().is_none());
            this.submit_manage_form(true, cx);
            assert!(this.manage.running_action.is_none());
            assert_eq!(this.manage.history.len(), 1);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("manage-apply-from-preview").is_none());
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn manage_connects_to_mock_live_bridge_and_renders_interactive_inbox(cx: &mut TestAppContext) {
    let _guard = BRIDGE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let addr = start_mock_bridge(|req| match req["op"].as_str().unwrap_or("") {
        "game_state" => json!({
            "phase": "in_game",
            "flow_state": "CanContinue",
            "is_live_match": false,
            "open_panels": ["PortalScreen"]
        }),
        "inbox_list" => json!({
            "messages": [
                {
                    "index": 0,
                    "title": "Transfer Offer for Antonio Silva",
                    "sender": {"name": "Arsenal"},
                    "read": false,
                    "must_respond": true
                },
                {
                    "index": 1,
                    "title": "Weekly Training Report",
                    "read": true
                }
            ]
        }),
        "ui_find" if req["type"] == "SIDropdown" => json!({"matches": [{
            "path": "0/menu", "type": "SIDropdown", "shown": true, "enabled": true,
            "ancestors": ["FMMenuDropdown"]
        }]}),
        "ui_find" if req["name"] == "FMMenuDropdownRowBody" => json!({"matches":
            (0..3).map(|row| json!({
                "path": format!("0/menu/{row}"), "name": "FMMenuDropdownRowBody",
                "shown": true, "enabled": true
            })).collect::<Vec<_>>()
        }),
        "ui_find" => json!({"matches": []}),
        "ui_press" => {
            assert!(matches!(req["path"].as_str(), Some("0/menu" | "0/menu/0")));
            json!({"pressed": true})
        }
        _ => json!({}),
    });

    let catalog = scratch_catalog("manage-live-bridge");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    // Point the app at our mock bridge via the Settings bridge-address path.
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.bridge_addr_input.update(cx, |input, cx| {
                input.set_value(addr.clone(), window, cx);
            });
            this.save_bridge_addr_setting(cx);
        });
    });
    cx.simulate_keystrokes("alt-8");
    drain_workers(&view, cx, |this| {
        this.manage.live.as_ref().is_some_and(|s| s.connected)
    });

    let (summary, connected) = cx.update(|_, app| view.read(app).manage.connection_summary());
    assert!(connected);
    assert!(summary.contains("CanContinue"), "{summary}");

    // Switch to Inbox and run game_inbox_list against the mock bridge.
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.select_manage_tab(ManageTab::Inbox, window, cx);
            this.run_manage_action("game_inbox_list", json!({}), false, cx);
        });
    });
    drain_workers(&view, cx, |this| !this.manage.inbox_messages.is_empty());

    assert_eq!(
        cx.update(|_, app| view.read(app).manage.inbox_messages.len()),
        2
    );
    assert!(
        cx.debug_bounds("manage-inbox-list").is_some(),
        "interactive inbox strip did not render"
    );

    // Full Preview -> Apply round-trip against the mock bridge (game_save).
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.select_manage_action("game_save", None, true, window, cx);
        });
    });
    cx.run_until_parked();
    let preview = cx
        .debug_bounds("manage-preview-action")
        .expect("Preview button for game_save");
    cx.simulate_click(preview.center(), gpui::Modifiers::none());
    drain_workers(&view, cx, |this| {
        this.manage
            .last_run
            .as_ref()
            .is_some_and(|r| r.action_name == "game_save" && r.is_dry_run())
    });
    assert!(cx.debug_bounds("manage-dry-run-banner").is_some());

    // Now click Apply Change and verify the bridge actually received save_game (with live-match guard passed).
    let apply = cx
        .debug_bounds("manage-apply-action")
        .expect("Apply button for game_save");
    cx.simulate_click(apply.center(), gpui::Modifiers::none());
    drain_workers(&view, cx, |this| {
        this.manage
            .last_run
            .as_ref()
            .is_some_and(|r| r.action_name == "game_save" && r.applied)
    });
    let outcome = cx.update(|_, app| {
        view.read(app)
            .manage
            .last_run
            .as_ref()
            .unwrap()
            .outcome
            .clone()
    });
    assert!(outcome.is_ok(), "apply game_save failed: {outcome:?}");

    fm_mcp::game::bridge::set_addr_override(None);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn advance_offer_opens_review_by_message_id_from_home(cx: &mut TestAppContext) {
    let _guard = BRIDGE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let addr = start_mock_bridge(|req| match req["op"].as_str().unwrap_or("") {
        "game_state" => json!({
            "phase": "in_game",
            "flow_state": "CanContinue",
            "is_live_match": false,
            "open_panels": ["PortalScreen"]
        }),
        "inbox_list" => json!({"messages": []}),
        op => panic!("unexpected bridge operation {op} during offer review"),
    });

    let catalog = scratch_catalog("manage-offer-blocker");
    let (view, cx) = open(cx, catalog.clone());
    cx.simulate_keystrokes("alt-9");
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.display_preferences_path = catalog.with_extension("display.json");
            this.bridge_addr_input.update(cx, |input, cx| {
                input.set_value(addr.clone(), window, cx);
            });
            this.save_bridge_addr_setting(cx);
            let run = manage_view::ActionRun::from_result(
                this.manage.take_run_id(),
                "game_advance".into(),
                "Advance".into(),
                json!({"apply": true}),
                true,
                1.0,
                Ok(json!({
                    "stopped": "blocked",
                    "blocker": {
                        "id": "offer-42",
                        "index": 2,
                        "title": "Transfer offer",
                        "tool": "game_trade_offer"
                    }
                })),
            );
            this.manage.record_run(run);
            cx.notify();
        });
    });
    cx.run_until_parked();
    let review = cx
        .debug_bounds("review-incoming-offer")
        .expect("offer blocker on Home");
    cx.simulate_click(review.center(), gpui::Modifiers::none());
    drain_workers(&view, cx, |this| {
        this.manage
            .last_run
            .as_ref()
            .is_some_and(|run| run.action_name == "game_trade_offer")
    });
    cx.update(|_, app| {
        let this = view.read(app);
        assert_eq!(this.view, View::Manage);
        assert_eq!(this.manage.tab, ManageTab::Recruitment);
        let run = this.manage.last_run.as_ref().unwrap();
        assert_eq!(
            run.arguments,
            json!({"message_id": "offer-42", "action": "read"})
        );
        assert_eq!(
            run.outcome.as_ref().unwrap_err().code,
            "precondition_failed"
        );
        assert!(this.manage.current_preview().is_none());
    });

    fm_mcp::game::bridge::set_addr_override(None);
    let _ = std::fs::remove_file(catalog.with_extension("display.json"));
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn player_and_staff_live_shortcuts_prefill_matching_manage_forms(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("manage-prefill");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    // Player transfer offer uses `name`
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.open_player_live_action("game_transfer_offer", "Antonio Silva", window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        let this = view.read(app);
        assert_eq!(this.view, View::Manage);
        assert_eq!(this.manage.tab, ManageTab::Recruitment);
        let form = this.manage.form.as_ref().unwrap();
        assert_eq!(form.spec.name, "game_transfer_offer");
        assert_eq!(
            form.text_values.get("name").map(String::as_str),
            Some("Antonio Silva")
        );
    });

    // Staff dismissal uses `staff`
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.open_player_live_action("game_staff_dismiss", "Bruno Lage", window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        let this = view.read(app);
        assert_eq!(this.manage.tab, ManageTab::Staff);
        let form = this.manage.form.as_ref().unwrap();
        assert_eq!(form.spec.name, "game_staff_dismiss");
        assert_eq!(
            form.text_values.get("staff").map(String::as_str),
            Some("Bruno Lage")
        );
    });

    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn settings_shows_live_bridge_controls_and_saves_shows_edit_journals(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("manage-settings-journals");
    let edits_dir = catalog.parent().unwrap().join("edits");
    let _ = std::fs::create_dir_all(&edits_dir);
    let journal_file = edits_dir.join(format!("test-{}.jsonl", std::process::id()));
    let dummy_src = catalog.with_extension("src.fm");
    let dummy_out = catalog.with_extension("edited.fm");
    std::fs::write(&dummy_src, b"dummy-src").unwrap();
    std::fs::write(&dummy_out, b"dummy-out").unwrap();
    let journal = fm_core::patch::Journal::for_patch(
        &dummy_src,
        &dummy_out,
        vec![fm_core::patch::EditRecord {
            uid: 7,
            field: String::from("ability.current"),
            section: String::from("game_db"),
            offset: 100,
            width: 2,
            before: vec![0x90, 0x00],
            after: vec![0xa0, 0x00],
        }],
    )
    .expect("build test journal");
    journal.write(&journal_file).expect("write test journal");

    let found = manage_view::list_journals(&catalog);
    assert!(found.iter().any(|j| j.path == journal_file));

    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    // Saves tab renders Load in Live Game and Edit History & Undo.
    cx.simulate_keystrokes("alt-5");
    drain_workers(&view, cx, |this| {
        this.edit_journals.iter().any(|j| j.path == journal_file)
    });
    assert!(cx.debug_bounds("saves-load-live").is_some());
    assert!(cx.debug_bounds("saves-edit-journals").is_some());

    // Settings renders Live Game Bridge card, plugin setup buttons, and persists Fog of War.
    let settings = cx
        .debug_bounds("settings-navigation")
        .expect("Settings button");
    cx.simulate_click(settings.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-live-bridge").is_some());
    assert!(cx.debug_bounds("settings-bridge-doctor").is_some());
    assert!(cx.debug_bounds("settings-setup-preview").is_some());
    assert!(cx.debug_bounds("settings-setup-install").is_some());

    {
        let _guard = BRIDGE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cx.update(|_, app| {
            view.update(app, |this, cx| this.set_fog_of_war(true, cx));
        });
        assert!(cx.update(|_, app| view.read(app).display_preferences.fog_of_war));
        assert_eq!(fm_mcp::fog::get(), fm_mcp::fog::FogOfWar::On);
        cx.update(|_, app| {
            view.update(app, |this, cx| this.set_fog_of_war(false, cx));
        });
        assert!(!cx.update(|_, app| view.read(app).display_preferences.fog_of_war));
        assert_eq!(fm_mcp::fog::get(), fm_mcp::fog::FogOfWar::Off);
    }

    let _ = std::fs::remove_file(&journal_file);
    let _ = std::fs::remove_file(&dummy_src);
    let _ = std::fs::remove_file(&dummy_out);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn interactive_domain_boards_render_when_live_data_is_loaded(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("manage-boards");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    cx.simulate_keystrokes("alt-8");
    cx.run_until_parked();

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.manage.boards.ingest(
                "game_team_sheet",
                &json!({
                    "complete": true,
                    "pitch": [{"selection_index": 0, "slot": "GK", "roles": ["SK"], "name": "Trubin"}],
                    "bench": [{"selection_index": 11, "slot": "S1", "roles": [], "name": "Soares"}],
                    "left_out": []
                }),
            );
            this.manage.boards.ingest(
                "game_tactic_effectiveness_read",
                &json!({
                    "tactic_slots": [{"tactic_slot": 1, "name": "4-3-3", "active": true}],
                    "effectiveness": {"overall": {"min": 82, "max": 82}},
                    "slots": [{"slot": 0, "position": "GK", "player": "Trubin"}]
                }),
            );
            this.manage.boards.ingest(
                "game_standings_read",
                &json!({
                    "competition": "Liga Portugal",
                    "tables": [{"group": null, "rows": [{"position": "1", "team": "SL Benfica", "played": "10", "goal_difference": "+20", "points": "28"}]}]
                }),
            );
            this.manage.boards.ingest(
                "game_staff_responsibilities_read",
                &json!({
                    "responsibilities": [{"area": "training", "responsibility": "General Training", "person": "Coach", "action": "Take Control"}]
                }),
            );
            this.manage.boards.ingest(
                "game_recruitment_read",
                &json!({
                    "scout_reports": [{"name": "Wonderkid", "club": "Porto", "positions": "AM (C)", "value": "€12M", "grade": 92}]
                }),
            );
            cx.notify();
        });
    });

    for (tab, board_selector) in [
        (ManageTab::MatchDay, "board-team-sheet"),
        (ManageTab::Tactics, "board-tactics"),
        (ManageTab::Club, "board-standings"),
        (ManageTab::Staff, "board-responsibilities"),
        (ManageTab::Recruitment, "board-recruitment-list"),
    ] {
        cx.update(|window, app| {
            view.update(app, |this, cx| this.select_manage_tab(tab, window, cx));
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds(board_selector).is_some(),
            "expected {board_selector} to render in {tab:?}"
        );
    }

    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn squad_custom_bulk_edit_and_direct_player_edit_stage_from_squad_tab(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("squad-custom-edit");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);

    let save_path = cx.update(|_, app| view.read(app).saves[0].path.clone());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.set_view(View::Squad, cx);
        });
    });
    // Let the background squad worker finish before injecting deterministic synthetic rows.
    drain_workers(&view, cx, |this| !this.squad.is_reading());

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let rows = crate::squad_view::rows(&[
                r#"{"uid":42,"name":"Antonio Silva","age":22,"positions":["DC"],"ability":{"current":155,"potential":178},"attributes":{"passing":14},"raw_condition":9200,"raw_match_sharpness":9000,"transfer_value":55000000,"height_cm":187,"left_foot":10,"right_foot":20,"reputation":{"home":7500,"current":7200,"world":6800},"team_slot":0}"#.to_owned(),
            ]);
            this.squad.finish(
                &save_path,
                Some(String::from("SL Benfica")),
                rows,
                String::from("1 player"),
            );
            this.squad.open(0);
            cx.notify();
        });
    });
    cx.run_until_parked();

    // Open direct fixed-width editor for the selected squad player first (while top panels are folded).
    let edit_btn = cx
        .debug_bounds("squad-player-edit-toggle")
        .expect("Edit stats button on opened squad player");
    cx.simulate_click(edit_btn.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| {
        view.read(app)
            .player_edit
            .as_ref()
            .is_some_and(|edit| edit.uid == 42)
    }));

    // Open Custom Bulk Edit panel and stage a custom preset.
    let toggle = cx
        .debug_bounds("squad-custom-bulk-toggle")
        .expect("Custom edit toggle in Squad");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("squad-custom-bulk-panel").is_some());

    cx.update(|_, app| {
        view.update(app, |this, cx| this.stage_custom_bulk_preset(cx));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("squad-bulk-confirm").is_some());
    assert!(cx.update(|_, app| view.read(app).custom_bulk_preset.is_some()));

    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn home_dashboard_and_fixtures_render_with_blocker_banner_and_match_depth(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("home-fixtures-wave2");
    let (view, cx) = open(cx, catalog.clone());
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(1600.)));
    select_a_save(&view, cx);

    let save_path = cx.update(|_, app| view.read(app).saves[0].path.clone());

    // Switch to Home Dashboard via Alt+9.
    cx.simulate_keystrokes("alt-9");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, app| view.read(app).view), View::Home);
    assert!(cx.debug_bounds("home-pane").is_some());

    // Wait for initial synthetic dashboard read and live probe workers to settle before injecting.
    drain_workers(&view, cx, |this| {
        !this.dashboard.is_reading() && !this.manage.probing_live
    });

    let upcoming_fixture = crate::fixtures_view::FixtureRow {
        fixture_uid: Some(9001),
        opponent_uid: None,
        competition_id: None,
        date: String::from("2026-09-01"),
        competition: String::from("Liga Portugal"),
        opponent: String::from("Sporting CP"),
        venue: String::from("Home"),
        played: false,
        score: None,
        result_tag: None,
        goals_for: None,
        goals_against: None,
    };
    let played_fixture = crate::fixtures_view::FixtureRow {
        fixture_uid: Some(9000),
        opponent_uid: None,
        competition_id: None,
        date: String::from("2026-08-22"),
        competition: String::from("Liga Portugal"),
        opponent: String::from("FC Porto"),
        venue: String::from("Away"),
        played: true,
        score: Some(String::from("2-1")),
        result_tag: Some("W"),
        goals_for: Some(2),
        goals_against: Some(1),
    };

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let data = crate::dashboard_view::DashboardData {
                club_name: Some(String::from("SL Benfica")),
                club_uid: Some(680),
                in_game_date: Some(String::from("2026-08-25")),
                next_match: Some(upcoming_fixture.clone()),
                recent_results: vec![played_fixture.clone()],
                squad_first_team: 24,
                squad_total: 42,
                avg_age: Some(24.5),
                avg_ca: Some(148.0),
                expiring_6m: 2,
                injured_count: 1,
                injured_players: vec![(
                    String::from("Antonio Silva"),
                    String::from("Pulled Hamstring · until 2026-09-10"),
                )],
                loaned_in: 1,
                loaned_out: 3,
                suspended: 0,
                latest_balance: Some(25_000_000),
                latest_income: Some(8_500_000),
                latest_expenditure: Some(4_200_000),
                latest_finance_month: Some(String::from("2026-08-01")),
            };
            this.dashboard.save = Some(save_path.clone());
            this.dashboard.finish(&save_path, data);
            this.manage.live = Some(fm_mcp::engine::LiveSnapshot {
                connected: true,
                addr: String::from("127.0.0.1:27127"),
                phase: Some(String::from("in_game")),
                flow_state: Some(String::from("Messages")),
                is_live_match: Some(false),
                match_screen: None,
                open_panels: vec![String::from("PortalScreen")],
                error: None,
            });
            cx.notify();
        });
    });
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("home-blocker-banner").is_some(),
        "expected home-blocker-banner when flow_state is Messages"
    );
    assert!(cx.debug_bounds("home-club-header").is_some());
    assert!(cx.debug_bounds("home-next-match").is_some());
    assert!(cx.debug_bounds("home-recent-results").is_some());

    // Switch to Fixtures via Alt+0.
    cx.simulate_keystrokes("alt-0");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, app| view.read(app).view), View::Fixtures);
    assert!(cx.debug_bounds("fixtures-pane").is_some());

    drain_workers(&view, cx, |this| !this.fixtures.is_reading());

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.fixtures.save = Some(save_path.clone());
            this.fixtures.finish(
                &save_path,
                Some(String::from("SL Benfica")),
                vec![upcoming_fixture],
                vec![played_fixture],
            );
            // Under FixtureFilter::All, upcoming rows come first (index 0), played at index 1.
            this.fixtures.select(Some(1));
            this.fixtures
                .set_match_stats(vec![crate::fixtures_view::MatchPlayerStat {
                    player: String::from("Vangelis Pavlidis"),
                    position: String::from("STC"),
                    started: true,
                    minutes: Some(90),
                    goals: 2,
                    assists: 0,
                    rating: Some(8.4),
                    entered: Some(0),
                    left: None,
                }]);
            cx.notify();
        });
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("fixture-row-0").is_some());
    assert!(cx.debug_bounds("fixture-row-1").is_some());
    assert!(
        cx.debug_bounds("fixture-match-depth").is_some(),
        "expected fixture-match-depth to render for selected played match"
    );

    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn command_palette_opens_with_ctrl_k_and_closes_with_escape(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("command-palette-wave2");
    let (view, cx) = open(cx, catalog.clone());
    drain_workers(&view, cx, |this| !this.scanning);

    assert!(!cx.update(|_, app| view.read(app).palette_open));
    assert!(cx.debug_bounds("command-palette-overlay").is_none());

    // Open with Ctrl+K.
    cx.simulate_keystrokes("ctrl-k");
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).palette_open));
    assert!(cx.debug_bounds("command-palette-overlay").is_some());
    assert!(cx.debug_bounds("command-palette-panel").is_some());

    // Filter palette by setting a query in palette_input.
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.palette_input.update(cx, |input, cx| {
                input.set_value(String::from("tactics"), window, cx);
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).palette_open));
    assert_eq!(
        cx.update(|_, app| view.read(app).palette_input.read(app).value().to_string()),
        "tactics"
    );
    assert!(cx.debug_bounds("command-palette-overlay").is_some());

    // Close with Escape. GPUI 0.2.2 retains stale debug_bounds between frames, so
    // `palette_open == false` proves the conditional overlay is no longer rendered.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).palette_open));

    // Toggle back open with Ctrl+K and close again with Ctrl+K.
    cx.simulate_keystrokes("ctrl-k");
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).palette_open));
    cx.simulate_keystrokes("ctrl-k");
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).palette_open));

    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn command_palette_enter_opens_tabs_and_settings_and_clears_query(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("command-palette-enter");
    let (view, cx) = open(cx, catalog.clone());
    drain_workers(&view, cx, |this| !this.scanning);

    cx.simulate_keystrokes("ctrl-k");
    cx.run_until_parked();
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.palette_input.update(cx, |input, cx| {
                input.set_value(String::from("settings"), window, cx);
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|window, app| {
        view.update(app, |this, cx| this.palette_enter(window, cx));
    });
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).palette_open));
    assert!(cx.update(|_, app| view.read(app).show_settings));

    // Reopening starts with an empty query rather than the previous one.
    cx.simulate_keystrokes("ctrl-k");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| view.read(app).palette_input.read(app).value().to_string()),
        ""
    );
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.palette_input.update(cx, |input, cx| {
                input.set_value(String::from("fixtures"), window, cx);
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|window, app| {
        view.update(app, |this, cx| this.palette_enter(window, cx));
    });
    cx.run_until_parked();
    assert!(!cx.update(|_, app| view.read(app).palette_open));
    assert_eq!(cx.update(|_, app| view.read(app).view), View::Fixtures);

    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn manage_structured_forms_2d_pitch_all_new_boards_autopoll_and_pending(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("manage-wave2-boards");
    let display_path = catalog.with_extension("display.json");
    let (view, cx) = open(cx, catalog.clone());
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(1600.)));
    select_a_save(&view, cx);

    cx.update(|_, app| {
        view.update(app, |this, _| {
            this.display_preferences_path = display_path.clone();
        });
    });

    cx.simulate_keystrokes("alt-8");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, app| view.read(app).view), View::Manage);
    drain_workers(&view, cx, |this| !this.manage.probing_live);

    // Toggle Auto-poll 5s via manage-autopoll-toggle and verify display_preferences flips.
    let initial_poll = cx.update(|_, app| view.read(app).display_preferences.auto_poll_live);
    let poll_btn = cx
        .debug_bounds("manage-autopoll-toggle")
        .expect("manage-autopoll-toggle button");
    cx.simulate_click(poll_btn.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    drain_workers(&view, cx, |this| !this.manage.probing_live);
    assert_eq!(
        cx.update(|_, app| view.read(app).display_preferences.auto_poll_live),
        !initial_poll
    );
    let poll_btn = cx
        .debug_bounds("manage-autopoll-toggle")
        .expect("manage-autopoll-toggle button after flip");
    cx.simulate_click(poll_btn.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    drain_workers(&view, cx, |this| !this.manage.probing_live);
    assert_eq!(
        cx.update(|_, app| view.read(app).display_preferences.auto_poll_live),
        initial_poll
    );

    // Inject connected LiveSnapshot with SubmitTeam blocker -> manage-blocker-banner renders.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.manage.live = Some(fm_mcp::engine::LiveSnapshot {
                connected: true,
                addr: String::from("127.0.0.1:27127"),
                phase: Some(String::from("in_game")),
                flow_state: Some(String::from("SubmitTeam")),
                is_live_match: Some(false),
                match_screen: None,
                open_panels: vec![String::from("TeamSelectionScreen")],
                error: None,
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("manage-blocker-banner").is_some(),
        "expected manage-blocker-banner for SubmitTeam flow_state"
    );

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.manage.running_action = Some("Testing".into());
            this.run_manage_action("game_state", json!({}), false, cx);
            assert_eq!(this.manage.running_action.as_deref(), Some("Testing"));
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("manage-action-pending").is_some());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.manage.running_action = None;
            cx.notify();
        });
    });

    // Structured JSON parameter form: game_squad_numbers_set (`numbers` KeyValueList).
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.select_manage_action("game_squad_numbers_set", None, true, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("manage-struct-param-numbers").is_some(),
        "expected structured editor for game_squad_numbers_set.numbers"
    );

    cx.update(|window, app| {
        view.update(app, |this, cx| {
            let kind = {
                let form = this.manage.form.as_ref().expect("open squad numbers form");
                let schema = crate::manage_forms::param_schema(&form.spec.input_schema, "numbers");
                crate::manage_forms::structured_kind(form.spec.name, "numbers", schema)
            };
            assert!(matches!(
                kind,
                crate::manage_forms::StructuredKind::KeyValueList { .. }
            ));
            let (key_in, val_in) = this
                .manage_struct_inputs
                .get("numbers")
                .cloned()
                .expect("structured inputs for numbers");
            key_in.update(cx, |input, cx| {
                input.set_value(String::from("Antonio Silva"), window, cx);
            });
            val_in.update(cx, |input, cx| {
                input.set_value(String::from("4"), window, cx);
            });
            this.add_structured_param_item("numbers", kind, window, cx);
            let encoded = this
                .manage
                .form
                .as_ref()
                .unwrap()
                .text_values
                .get("numbers")
                .cloned()
                .expect("encoded JSON for numbers");
            let parsed: Value = serde_json::from_str(&encoded).expect("valid encoded JSON");
            assert_eq!(parsed, json!([{"name": "Antonio Silva", "number": 4}]));

            this.remove_structured_param_item("numbers", kind, 0, window, cx);
            assert!(
                !this
                    .manage
                    .form
                    .as_ref()
                    .unwrap()
                    .text_values
                    .contains_key("numbers"),
                "removing sole entry should clear numbers value"
            );
        });
    });
    cx.run_until_parked();

    // Ingest valid JSON payloads for all new Wave 2 interactive domain boards + 2D pitch.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.manage.boards.ingest(
                "game_tactic_effectiveness_read",
                &json!({
                    "tactic_slots": [{"tactic_slot": 1, "name": "4-3-3 Press", "active": true}],
                    "effectiveness": {"overall": {"min": 84, "max": 86}},
                    "slots": [
                        {"slot": 0, "position": "GK", "player": "Trubin"},
                        {"slot": 1, "position": "DC", "player": "Antonio Silva"},
                        {"slot": 2, "position": "ST", "player": "Pavlidis"}
                    ]
                }),
            );
            this.manage.boards.ingest(
                "game_team_instructions_read",
                &json!({
                    "in_possession": [
                        {"index": 0, "value": "Higher Tempo", "editable": true}
                    ],
                    "out_of_possession": [
                        {"index": 0, "value": "High Press", "editable": true}
                    ]
                }),
            );
            this.manage.boards.ingest(
                "game_opposition_instructions_read",
                &json!({
                    "advisor": "Assistant Manager",
                    "advice": "Press their playmaker tightly.",
                    "players": [
                        {"player": "Gyokeres", "position": "STC", "rating": "7.8", "editable": true}
                    ]
                }),
            );
            this.manage.boards.ingest(
                "game_set_piece_routine",
                &json!({
                    "side": "left",
                    "preview": {"set_piece_type": "Corners", "scenario": "attacking", "side": "left"},
                    "routines": ["1", "2"],
                    "current_routine": "1",
                    "slots": [
                        {"slot": "A1", "area": "Attack", "category": "Aerial Threats", "instruction": "Attack Near Post"}
                    ]
                }),
            );
            this.manage.boards.ingest(
                "game_transfer_activity_read",
                &json!({
                    "activity_tab": "Activity (1)",
                    "transfer_budget": "25M €",
                    "wage_budget": "1.4M €/m",
                    "empty": false,
                    "entries": ["Antonio Silva"],
                    "selected_player": "Antonio Silva",
                    "offers": [
                        {"club": "Arsenal", "kind": "Transfer", "terms": ["55M €"], "status": "Pending", "amount": "55M €"}
                    ]
                }),
            );
            this.manage.boards.ingest(
                "game_scouting_read",
                &json!({
                    "section": "focuses",
                    "header": "Recruitment Focuses",
                    "count": 1,
                    "focuses": [
                        {"name": "South America U21", "results": "18 matches", "count": 18}
                    ]
                }),
            );
            this.manage.boards.ingest(
                "game_training_intensity_read",
                &json!({
                    "count": 2,
                    "bands": [
                        {"index": 0, "condition": "Very Low", "intensity": "No Pitch Work", "enabled": true},
                        {"index": 4, "condition": "Excellent", "intensity": "Double Intensity", "enabled": true}
                    ]
                }),
            );
            this.manage.boards.ingest(
                "game_data_hub_read",
                &json!({
                    "tab": "Key Findings",
                    "tabs": ["Key Findings", "Last Match"],
                    "summary": "Strong pressing output.",
                    "radars": [
                        {"title": "OVERALL", "scope": "League", "verdict": "Above average", "stats": {"Pass %": "87%"}}
                    ],
                    "highlights": [
                        {"title": "Attack", "verdict": "Excellent", "comment": "High xG per game."}
                    ]
                }),
            );
            this.manage.boards.ingest(
                "game_opposition_report_read",
                &json!({
                    "tab": "Overview",
                    "tabs": ["Overview", "Formation"],
                    "next_match": {
                        "opponent": "FC Porto",
                        "standing": "2nd in Liga Portugal",
                        "competition": "Liga Portugal",
                        "venue": "Away",
                        "date": "2026-09-01",
                        "time": "20:30"
                    },
                    "manager": {"name": "Vitor Bruno", "preferred_formation": "4-2-3-1"},
                    "notable_players": [
                        {"player": "Samu", "position": "STC", "stat": "Top Scorer", "value": "12"}
                    ],
                    "summary": "Dangerous on the counter."
                }),
            );
            cx.notify();
        });
    });

    for (tab, selectors) in [
        (
            ManageTab::Tactics,
            &[
                "board-pitch-view",
                "board-team-instructions",
                "board-opposition-instructions",
                "board-set-pieces",
            ][..],
        ),
        (
            ManageTab::Recruitment,
            &["board-transfer-activity", "board-scouting"][..],
        ),
        (ManageTab::Training, &["board-training-intensity"][..]),
        (ManageTab::Club, &["board-data-hub"][..]),
        (ManageTab::MatchDay, &["board-opposition-report"][..]),
    ] {
        cx.update(|window, app| {
            view.update(app, |this, cx| this.select_manage_tab(tab, window, cx));
        });
        cx.run_until_parked();
        for selector in selectors {
            assert!(
                cx.debug_bounds(selector).is_some(),
                "expected {selector} to render in {tab:?}"
            );
        }
    }

    let _ = std::fs::remove_file(&display_path);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn squad_best_xi_saved_multifield_presets_notes_language_and_live_shortlist_sync(
    cx: &mut TestAppContext,
) {
    let catalog = scratch_catalog("squad-wave2-features");
    let display_path = catalog.with_extension("display.json");
    let presets_path = catalog.with_extension("custom-presets.json");
    let notes_path = catalog.with_extension("notes.json");
    let shortlist_path = catalog.with_extension("shortlist.json");

    let (view, cx) = open(cx, catalog.clone());
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(1600.)));
    select_a_save(&view, cx);

    let save_path = cx.update(|_, app| view.read(app).saves[0].path.clone());

    // Isolate all persisted config/data files to scratch files next to catalog.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.display_preferences_path = display_path.clone();
            this.custom_presets_path = presets_path.clone();
            this.notes_path = notes_path.clone();
            this.shortlist_path = shortlist_path.clone();
            this.set_view(View::Squad, cx);
        });
    });
    drain_workers(&view, cx, |this| !this.squad.is_reading());

    // Inject 11 first-team players covering GK, defenders, midfielders, wingers, and striker.
    let synthetic_squad: Vec<String> = [
        (101, "Anatoliy Trubin", "GK", 156, 172),
        (102, "Alvaro Carreras", "DL", 148, 165),
        (103, "Antonio Silva", "DC", 155, 178),
        (104, "Nicolas Otamendi", "DC", 152, 155),
        (105, "Alexander Bah", "DR", 150, 160),
        (106, "Florentino Luis", "DM", 151, 164),
        (107, "Orkun Kokcu", "MC", 158, 170),
        (108, "Fredrik Aursnes", "MC", 154, 158),
        (109, "Kerem Akturkoglu", "AML", 153, 165),
        (110, "Angel Di Maria", "AMR", 157, 160),
        (111, "Vangelis Pavlidis", "ST", 154, 166),
    ]
    .into_iter()
    .map(|(uid, name, pos, ca, pa)| {
        json!({
            "uid": uid,
            "name": name,
            "age": 24,
            "positions": [pos],
            "natural_positions": [pos],
            "ability": {"current": ca, "potential": pa},
            "attributes": {
                "reflexes": 15, "handling": 15, "positioning": 15, "marking": 15,
                "tackling": 15, "passing": 15, "dribbling": 15, "finishing": 15,
                "crossing": 15, "vision": 15, "decisions": 15, "composure": 15,
                "pace": 15, "stamina": 15, "strength": 15, "work_rate": 15
            },
            "raw_condition": 9500,
            "raw_match_sharpness": 9200,
            "transfer_value": 25_000_000,
            "height_cm": 182,
            "left_foot": 12,
            "right_foot": 20,
            "reputation": {"home": 7200, "current": 7000, "world": 6500},
            "team_slot": 0
        })
        .to_string()
    })
    .collect();

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let rows = crate::squad_view::rows(&synthetic_squad);
            this.squad.finish(
                &save_path,
                Some(String::from("SL Benfica")),
                rows,
                String::from("11 players"),
            );
            cx.notify();
        });
    });
    cx.run_until_parked();

    // Open Best XI panel and verify 11 starters are assigned.
    let best_xi_btn = cx
        .debug_bounds("squad-best-xi-toggle")
        .expect("squad-best-xi-toggle button");
    cx.simulate_click(best_xi_btn.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("squad-best-xi-panel").is_some());
    assert_eq!(
        cx.update(|_, app| { view.read(app).best_xi.as_ref().map(|r| r.starters.len()) }),
        Some(11)
    );

    // Multi-field custom preset draft: add 2 fields, save to scratch file, stage, then delete.
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.custom_bulk_field = "condition";
            this.custom_bulk_op = fm_core::patch::PresetOp::Set(0);
            this.custom_bulk_value.update(cx, |input, cx| {
                input.set_value(String::from("10000"), window, cx);
            });
            this.add_custom_preset_draft_field(cx);

            this.custom_bulk_field = "match_sharpness";
            this.custom_bulk_op = fm_core::patch::PresetOp::AtLeast(0);
            this.custom_bulk_value.update(cx, |input, cx| {
                input.set_value(String::from("9500"), window, cx);
            });
            this.add_custom_preset_draft_field(cx);
            assert_eq!(this.custom_preset_draft.len(), 2);

            this.custom_preset_name.update(cx, |input, cx| {
                input.set_value(String::from("Match Ready"), window, cx);
            });
            this.save_custom_preset(cx);
            assert!(this.custom_presets_error.is_none());

            let reloaded = crate::custom_presets::load_from(&presets_path);
            let saved = reloaded
                .find("Match Ready")
                .expect("Match Ready preset persisted to scratch file");
            assert_eq!(saved.fields.len(), 2);

            this.stage_saved_custom_preset("Match Ready", cx);
            assert_eq!(this.bulk_pending.as_deref(), Some("Match Ready"));
            assert_eq!(
                this.custom_bulk_preset
                    .as_ref()
                    .map(|preset| preset.fields.len()),
                Some(2)
            );

            this.delete_custom_preset("Match Ready", cx);
            assert!(this.custom_presets.find("Match Ready").is_none());
            assert!(
                crate::custom_presets::load_from(&presets_path)
                    .find("Match Ready")
                    .is_none()
            );
        });
    });

    // Per-career entity note save + persisted JSON round-trip.
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.note_input.update(cx, |input, cx| {
                input.set_value(String::from("Priority contract renewal"), window, cx);
            });
            this.save_entity_note(crate::notes::NoteKind::Player, 103, cx);
            assert!(this.notes_error.is_none());
        });
    });
    let reloaded_notes = crate::notes::load_from(&notes_path);
    assert_eq!(
        reloaded_notes.get("Synthetic", crate::notes::NoteKind::Player, 103),
        Some("Priority contract renewal")
    );

    // Open Settings: verify Language card + Auto-poll toggle, switch PT -> EN.
    let settings = cx
        .debug_bounds("settings-navigation")
        .expect("Settings button");
    cx.simulate_click(settings.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-language-card").is_some());
    assert!(cx.debug_bounds("settings-autopoll-toggle").is_some());

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.set_language(crate::i18n::Language::Portuguese, cx);
            assert_eq!(
                this.display_preferences.language,
                crate::i18n::Language::Portuguese
            );
            assert_eq!(this.tr("Squad"), "Plantel");

            this.set_language(crate::i18n::Language::English, cx);
            assert_eq!(
                this.display_preferences.language,
                crate::i18n::Language::English
            );
            assert_eq!(this.tr("Squad"), "Squad");
        });
    });

    // Live shortlist sync over mock bridge under BRIDGE_LOCK.
    {
        let _guard = BRIDGE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let addr = start_mock_bridge(|req| match req["op"].as_str().unwrap_or("") {
            "game_state" => json!({
                "phase": "in_game",
                "flow_state": "CanContinue",
                "is_live_match": false,
                "open_panels": ["RecruitmentShortlistTool"]
            }),
            "ui_find" => match (req["name"].as_str(), req["under"].as_str()) {
                (Some("RecruitmentShortlistTool"), _) => json!({
                    "matches": [{
                        "path": "0/1",
                        "name": "RecruitmentShortlistTool",
                        "shown": true,
                        "children": 2
                    }]
                }),
                (Some("playertableshortlist"), _) => json!({
                    "matches": [{
                        "path": "0/1/1",
                        "name": "playertableshortlist",
                        "shown": true,
                        "children": 3
                    }]
                }),
                (_, Some("0/1")) => json!({
                    "matches": [{
                        "path": "0/1/0",
                        "name": "shortlist-name",
                        "text": "Default",
                        "shown": true
                    }]
                }),
                (_, Some("0/1/1")) => json!({
                    "matches": [{
                        "path": "0/1/1/2/0/0/0/2/0",
                        "name": "text",
                        "text": "Antonio Silva",
                        "shown": true
                    }]
                }),
                _ => json!({"matches": []}),
            },
            _ => json!({}),
        });
        fm_mcp::game::bridge::set_addr_override(Some(addr));

        cx.update(|_, app| {
            view.update(app, |this, cx| {
                this.start_shortlist_import_from_game(cx);
            });
        });
        drain_workers(&view, cx, |this| !this.shortlist_sync_running);

        let sync_status = cx.update(|_, app| view.read(app).shortlist_sync_status.clone());
        assert!(
            matches!(sync_status, Some(Ok(ref msg)) if msg.contains("Synced 1")),
            "expected shortlist sync to import 1 player, got {sync_status:?}"
        );

        fm_mcp::game::bridge::set_addr_override(None);
    }

    let _ = std::fs::remove_file(&display_path);
    let _ = std::fs::remove_file(&presets_path);
    let _ = std::fs::remove_file(&notes_path);
    let _ = std::fs::remove_file(&shortlist_path);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn sidebar_caps_at_three_saves_players_column_picker_and_tabbed_club_profile(
    cx: &mut TestAppContext,
) {
    let catalog = scratch_catalog("wave3-ux");
    let display_path = catalog.with_extension("display.json");
    let (view, cx) = open(cx, catalog.clone());
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(1100.)));

    let now = std::time::SystemTime::now();
    let hour = Duration::from_secs(3_600);
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.display_preferences_path = display_path.clone();
            this.saves = (0..5)
                .map(|i| crate::saves::SaveEntry {
                    path: std::path::PathBuf::from(format!("/nonexistent/benfica-{i}.fm")),
                    name: String::from("SL Benfica"),
                    file_name: format!("SL Benfica - {i}.fm"),
                    size_bytes: 1_000,
                    modified: Some(now - (5 - i as u32) * hour),
                    info: None,
                    error: None,
                    read_ms: 1.0,
                })
                .collect();
            this.selected = Some(4);
            cx.notify();
        });
    });
    cx.run_until_parked();

    // Career starts minimized; expanding reveals only the 3 newest saves + expand-more toggle.
    let career_hdr = cx
        .debug_bounds("career-SL Benfica")
        .expect("SL Benfica career header");
    assert!(cx.debug_bounds("save-4").is_none());
    cx.simulate_click(career_hdr.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds("save-4").is_some(), "newest save visible");
    assert!(cx.debug_bounds("save-3").is_some());
    assert!(cx.debug_bounds("save-2").is_some());
    assert!(
        cx.debug_bounds("save-1").is_none(),
        "4th oldest save should be hidden until expanded"
    );
    let more_btn = cx
        .debug_bounds("career-more-saves-0")
        .expect("Show older saves toggle");
    cx.simulate_click(more_btn.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("save-0").is_some(),
        "oldest save should appear after expanding"
    );

    // Players column picker toggles optional columns and persists preferences.
    let col_toggle = cx
        .debug_bounds("players-columns-toggle")
        .expect("Columns toggle in Players");
    cx.simulate_click(col_toggle.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("players-columns-bar").is_some());
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.toggle_player_column("est_value", cx);
        });
    });
    cx.run_until_parked();
    assert!(cx.update(|_, app| {
        view.read(app)
            .display_preferences
            .player_columns
            .iter()
            .any(|c| c == "est_value")
    }));

    // Tabbed Club Profile drawer renders all 5 tabs cleanly without crashing or "Unknown" dumps.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.snapshots = vec![fm_store::Snapshot {
                id: 1,
                source: String::from("/nonexistent/benfica-4.fm"),
                save_name: String::from("SL Benfica"),
                game: String::from("FM27"),
                build: String::new(),
                game_date: None,
                size_bytes: 1_000,
                imported_at: String::new(),
            }];
            this.view = View::Catalog(fm_store::View::Clubs);
            let mut profile =
                crate::club_profile::ClubProfile::opening(1, 7, String::from("SL Benfica"));
            let club_json = json!({
                "club": {
                    "uid": 7,
                    "name": "SL Benfica",
                    "short_name": "Benfica",
                    "nation_id": "Portugal",
                    "reputation": 8450,
                    "gender": "men"
                },
                "finances": [
                    {"month": "2027-01", "balance": 45000000, "transfer_budget_remaining": 18000000, "wage_budget_weekly": 1200000}
                ],
                "facilities": [
                    {"training_facilities": 19, "youth_facilities": 20, "corporate_facilities": "state_of_the_art"}
                ],
                "stadiums": [
                    {"name": "Estádio da Luz", "capacity": 64642, "pitch_length_dm": 1050, "pitch_width_dm": 680, "unknown": {"u17": 1}}
                ],
                "sponsorships": [
                    {"kind": "shirt", "annual_value": 12000000, "unknown": {"flag10": 1}}
                ],
                "staff": [
                    {"uid": 100, "unique_id": 2001, "name": "Bruno Lage", "job": "manager", "age": 49, "wage": 45000, "unknown": {"r4": 1}}
                ],
                "affiliates": [
                    {"club_names": ["SL Benfica", null, "Estrela"], "group_index": 0}
                ]
            })
            .to_string();
            profile.finish_formatted(1, 7, Ok(Some(club_json)), &this.display_preferences);
            assert!(profile.summary.is_some());
            assert_eq!(profile.staff_roster.len(), 1);
            // Verify zero "Unknown" or literal "null" leaked into any flattened section field.
            let crate::staff_profile::Detail::Ready(groups) = &profile.detail else {
                panic!("expected Ready club detail");
            };
            for group in groups {
                for field in &group.fields {
                    assert!(
                        !field.label.contains("Unknown"),
                        "leaked Unknown label: {}",
                        field.label
                    );
                    assert!(
                        !field.value.contains("null"),
                        "leaked literal null value: {}",
                        field.value
                    );
                }
            }
            this.club_profile = Some(profile);
            this.club_profile_tab = 0;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("club-profile-popup").is_some());
    for tab_idx in 0..5 {
        cx.update(|_, app| {
            view.update(app, |this, cx| {
                this.club_profile_tab = tab_idx;
                cx.notify();
            });
        });
        cx.run_until_parked();
    }

    let _ = std::fs::remove_file(&display_path);
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn live_boards_render_separate_visible_reports_in_every_domain(cx: &mut TestAppContext) {
    let path = scratch_catalog("live-boards");
    let (view, cx) = open(cx, path.clone());
    cx.simulate_keystrokes("alt-8");
    cx.update(|_, app| view.update(app, |this, cx| {
        let b = &mut this.manage.boards;
        for (tool, value) in [
            ("game_staff_read",json!({"staff":[{"name":"Kenny","visible_cells":["Adjunto"],"ca":198}]})),
            ("game_staff_search",json!({"staff":[],"note":"Only visible rows."})),
            ("game_player_search",json!({"players":[{"name":"Ada","position":"GK","pa":200}]})),
            ("game_youth_candidates_read",json!({"preview":[{"position":"GK","grade":"B+"},{"position":"DC","grade":16}]})),
            ("game_internationals_read",json!({"players":[{"player":"Rui","nation":"Portugal","competition":"Friendly"}],"complete":false})),
            ("game_internationals_manage",json!({"player":"Rui","current":"45 mins","options":[{"label":"45 mins","current":true}]})),
            ("game_meeting",json!({"prompts":["Tempo de jogo?"],"groups":[{"title":"Resposta","options":[{"label":"Conversar"}]}]})),
            ("game_advance",json!({"stopped":"blocked","blocker":{"title":"Decisão necessária"}})),
            ("game_preferences_set",json!({"applied":true,"language":"English","verified":true})),
        ] {
            b.ingest(tool,&value);
        }
        let r = &b.live_results;
        assert_eq!(r["game_staff_read"].lines[0],("Kenny".into(),"Adjunto".into()));
        assert!(r["game_staff_search"].lines.is_empty());
        assert_eq!(r["game_player_search"].lines[0],("Ada".into(),"GK".into()));
        assert_eq!(r["game_youth_candidates_read"].lines[0].1,"B+");
        assert_eq!(r["game_youth_candidates_read"].lines[1].1,"16");
        assert!(r["game_internationals_read"].partial);
        assert!(r["game_advance"].notes.contains(&"Decisão necessária".to_string()));
        cx.notify();
    }));
    for (tab, sel, result_selector) in [
        (
            ManageTab::Career,
            "board-live-language",
            "live-result-game_preferences_set",
        ),
        (
            ManageTab::Inbox,
            "board-live-meetings",
            "live-result-game_meeting",
        ),
        (
            ManageTab::Staff,
            "board-live-staff",
            "live-result-game_staff_search",
        ),
        (
            ManageTab::Recruitment,
            "board-live-player-search",
            "live-result-game_player_search",
        ),
        (
            ManageTab::Squad,
            "board-live-internationals",
            "live-result-game_internationals_read",
        ),
        (
            ManageTab::Squad,
            "board-live-youth",
            "live-result-game_youth_candidates_read",
        ),
    ] {
        cx.update(|window, app| {
            view.update(app, |this, cx| this.select_manage_tab(tab, window, cx))
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds(sel).is_some(), "missing {sel}");
        assert!(
            cx.debug_bounds(result_selector).is_some(),
            "missing {result_selector}"
        );
    }
    let _ = std::fs::remove_file(path);
}

#[gpui::test]
fn quick_language_button_only_previews_and_changing_the_language_invalidates_apply(
    cx: &mut TestAppContext,
) {
    let path = scratch_catalog("live-buttons");
    let (view, cx) = open(cx, path.clone());
    cx.simulate_keystrokes("alt-8");
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.select_manage_tab(ManageTab::Career, window, cx)
        })
    });
    cx.run_until_parked();
    let button = cx.debug_bounds("live-language-pt").expect("PT shortcut");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    drain_workers(&view, cx, |this| {
        this.manage
            .last_run
            .as_ref()
            .is_some_and(|run| run.action_name == "game_preferences_set")
    });
    cx.update(|_, app| {
        view.update(app, |this, _| {
            let ctx = &mut this.manage;
            let run = ctx
                .current_preview()
                .expect("preview ready for explicit confirmation");
            assert!(!run.applied);
            assert_eq!(run.arguments["apply"], false);
            assert_eq!(run.arguments["language"], "portuguese");
            assert!(ctx.boards.live_results["game_preferences_set"].preview);
            ctx.form
                .as_mut()
                .unwrap()
                .set_text("language", "english".into());
            assert!(
                ctx.current_preview().is_none(),
                "changed arguments require a new preview"
            );
        })
    });
    let _ = std::fs::remove_file(path);
}

#[gpui::test]
fn palette_recents_only_record_runs_and_reopen_without_apply(cx: &mut TestAppContext) {
    let path = scratch_catalog("palette-recent");
    let (view, cx) = open(cx, path.clone());
    cx.update(|window, app| {
        view.update(app, |t, cx| {
            let tools = [
                "game_state",
                "game_staff_read",
                "game_player_search",
                "game_inbox_list",
                "game_national_pool_read",
                "game_staff_search",
                "game_preferences_set",
                "game_staff_read",
            ];
            for (i, name) in tools.iter().enumerate() {
                t.manage.record_run(manage_view::ActionRun::from_result(
                    i as u64,
                    name.to_string(),
                    name.to_string(),
                    json!({"apply":false}),
                    false,
                    0.,
                    Ok(json!({"dry_run":true})),
                ));
            }
            // Seeing a form is not an execution.
            t.select_manage_action("game_cup_draw", None, false, window, cx);
            assert_eq!(
                t.manage.recent_tools,
                [
                    "game_staff_read",
                    "game_preferences_set",
                    "game_staff_search",
                    "game_national_pool_read",
                    "game_inbox_list"
                ]
            );
            t.manage.preview_id = Some(7);
        })
    });
    cx.simulate_keystrokes("ctrl-k");
    cx.update(|window, app| {
        view.update(app, |t, cx| {
            t.palette_input
                .update(cx, |i, cx| i.set_value("> ", window, cx))
        })
    });
    cx.run_until_parked();
    let recent = cx
        .debug_bounds("palette-recent-game_preferences_set")
        .unwrap();
    let all = cx
        .debug_bounds("palette-tool-game_preferences_set")
        .unwrap();
    assert!(recent.origin.y < all.origin.y);
    cx.simulate_click(recent.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.update(|_, app| {
        let t = view.read(app);
        assert!(!t.palette_open);
        assert_eq!(
            t.manage.form.as_ref().unwrap().spec.name,
            "game_preferences_set"
        );
        assert!(t.manage.preview_id.is_none() && t.manage.displayed_run().is_none());
        assert_eq!(t.manage.history.len(), 8);
        assert!(t.manage.running_action.is_none());
    });
    let _ = std::fs::remove_file(path);
}

#[gpui::test]
fn runner_copies_the_complete_pretty_output_not_another_tools_result(cx: &mut TestAppContext) {
    let path = scratch_catalog("runner-copy");
    let (view, cx) = open(cx, path.clone());
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(1680.)));
    cx.simulate_keystrokes("alt-8");
    cx.run_until_parked();
    let output =
        json!({"name":"Seleção","rows":(0..80).map(|i|json!({"i":i})).collect::<Vec<_>>()});
    cx.update(|w, app| {
        view.update(app, |t, cx| {
            t.manage.tab = ManageTab::AllActions;
            t.select_manage_action("game_state", None, false, w, cx);
            t.manage.record_run(manage_view::ActionRun::from_result(
                3,
                "game_state".into(),
                "Game state".into(),
                json!({}),
                false,
                0.,
                Ok(output.clone()),
            ));
            cx.notify();
        })
    });
    cx.run_until_parked();
    let b = cx.debug_bounds("manage-result-copy").unwrap();
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    assert_eq!(
        cx.update(|_, app| app.read_from_clipboard().and_then(|i| i.text())),
        Some(serde_json::to_string_pretty(&output).unwrap())
    );
    cx.update(|w, app| {
        view.update(app, |t, cx| {
            t.select_manage_action("game_staff_read", None, false, w, cx)
        })
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        let t = view.read(app);
        assert_eq!(t.manage.tab, ManageTab::AllActions);
        assert_eq!(t.manage.form.as_ref().unwrap().spec.name, "game_staff_read");
        assert!(t.manage.displayed_run().is_none());
    });
    assert!(cx.debug_bounds("manage-result-empty").is_some());
    let _ = std::fs::remove_file(path);
}

#[gpui::test]
fn career_national_card_offers_four_workflows_but_does_not_run_a_write(cx: &mut TestAppContext) {
    let path = scratch_catalog("career-national-actions");
    let (view, cx) = open(cx, path.clone());
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(1600.)));
    cx.simulate_keystrokes("alt-8");
    cx.run_until_parked();
    let title = cx.debug_bounds("board-career-national-title").unwrap();
    let actions = cx.debug_bounds("board-career-national-actions").unwrap();
    assert!(actions.origin.y >= title.bottom());
    for id in [
        "career-national-pool",
        "career-staff-adverts",
        "career-tactic-slots",
        "career-cup-draw",
    ] {
        assert!(cx.debug_bounds(id).is_some());
    }
    let b = cx.debug_bounds("career-cup-draw").unwrap();
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.update(|_, app| {
        let t = view.read(app);
        assert_eq!(t.manage.form.as_ref().unwrap().spec.name, "game_cup_draw");
        assert!(t.manage.running_action.is_none() && t.manage.history.is_empty());
    });
    let _ = std::fs::remove_file(path);
}

#[test]
fn an_inflight_preview_from_a_previous_runner_visit_stays_in_history_only() {
    let mut m = manage_view::ManageView::new();
    let name = "game_preferences_set";
    let args = json!({"language":"english","apply":false});
    let id = m.take_run_id();
    m.begin_runner_visit();
    m.select_action(name, Some(&args));
    m.record_run(manage_view::ActionRun::from_result(
        id,
        name.into(),
        name.into(),
        args.clone(),
        false,
        0.,
        Ok(json!({"dry_run":true})),
    ));
    assert!(m.current_preview().is_none() && m.last_run.is_none());
    assert_eq!(m.history[0].id, id);
    let id = m.take_run_id();
    m.record_run(manage_view::ActionRun::from_result(
        id,
        name.into(),
        name.into(),
        args,
        false,
        0.,
        Ok(json!({"dry_run":true})),
    ));
    assert_eq!(m.current_preview().unwrap().id, id);
}
