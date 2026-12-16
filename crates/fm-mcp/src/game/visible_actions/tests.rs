//! Synthetic bridge contract fixtures, not captures from a running Football Manager.
use super::*;
use crate::engine;
use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
use crate::game::ui::fake;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn node(path: &str, name: &str, kind: &str, text: Option<&str>) -> Value {
    fake::element(path, Some(name), kind, text, &[])
}
fn scripted(mut respond: impl FnMut(&Value) -> Value + Send + 'static) -> ScriptedServer {
    ScriptedServer::start(move |line| {
        let q = serde_json::from_str(line).unwrap();
        json!({"id":id_of(line),"ok":true,"result":respond(&q)}).to_string()
    })
}
fn count(c: &AtomicUsize) -> usize {
    c.load(Ordering::SeqCst)
}

#[test]
fn inbox_flags_do_not_open_message_repeat_dispatch_or_accept_stale_readback() {
    for (action, want, lands) in [
        ("read", true, true),
        ("unread", false, true),
        ("important", true, true),
        ("read", true, false),
        ("important", true, false),
    ] {
        let n = Arc::new(AtomicUsize::new(0));
        let seen = n.clone();
        let mut flag = !want;
        let srv = scripted(move |q| match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            // A real inbox contains many unhydrated rows and nonunique titles. The caller
            // must not need a hydrated list in order to target the native reference.
            "inbox_list" => json!({"partial":true,"count":73,"returned":2,
                "messages":[{"id":"news:72","title":"Agenda"},{"id":"news:73","title":"Agenda"}]}),
            "inbox_mark" => {
                assert_eq!(q["message_id"], "news:73");
                assert_eq!(q["action"], action);
                assert_eq!(q["confirm"], true);
                assert!(q.get("index").is_none());
                let before = flag;
                if before != want {
                    seen.fetch_add(1, Ordering::SeqCst);
                    if lands {
                        flag = want;
                    }
                }
                json!({"message_id":"news:73","action":action,"before":before,
                    "after":flag,"dispatched":before != want})
            }
            unexpected => panic!("message must not be opened or dispatched by {unexpected}"),
        });
        let _env = BridgeEnv::set(srv.addr());
        let mark = |apply| {
            engine::execute(
                "game_inbox_mark",
                &json!({"action":action,"message_id":"news:73","apply":apply}),
            )
        };
        assert_eq!(mark(false).unwrap()["dry_run"], true);
        let result = mark(true);
        if lands {
            assert_eq!(result.unwrap()["verified"], true);
            assert_eq!(mark(true).unwrap()["changed"], false);
        } else {
            assert!(result.is_err());
        }
        let requests: Vec<_> = srv
            .requests()
            .into_iter()
            .map(|q| q["op"].clone())
            .collect();
        let expected = if lands { 2 } else { 1 };
        assert_eq!(
            requests.iter().filter(|op| *op == "inbox_mark").count(),
            expected
        );
        assert!(
            requests
                .iter()
                .all(|op| op == "game_state" || op == "inbox_mark")
        );
        assert_eq!(count(&n), 1);
    }
}
#[test]
fn important_ack_or_another_messages_star_does_not_confirm_or_repeat_the_write() {
    for reply in [
        json!({"message_id":"news:73","action":"important","before":false,"dispatched":true}),
        json!({"message_id":"news:74","action":"important","before":false,"after":true,"dispatched":true}),
    ] {
        let srv = scripted(move |q| match q["op"].as_str() {
            Some("game_state") => json!({"is_live_match":false}),
            Some("inbox_mark") => {
                assert_eq!(q["message_id"], "news:73");
                assert_eq!(q["action"], "important");
                assert_eq!(q["confirm"], true);
                reply.clone()
            }
            op => panic!("unexpected inbox op {op:?}"),
        });
        let _env = BridgeEnv::set(srv.addr());
        let error = engine::execute(
            "game_inbox_mark",
            &json!({"action":"important","message_id":"news:73","apply":true}),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::reply::Code::NotConfirmed);
        assert!(!error.retryable);
        assert_eq!(
            srv.requests()
                .iter()
                .filter(|q| q["op"] == "inbox_mark")
                .count(),
            1
        );
    }
}
#[test]
fn mark_refuses_missing_or_ambiguous_persistent_ids_without_ui_fallback() {
    for error in [
        "message_id not found",
        "more than one inbox message has the requested persistent ID",
        "NewsItemIsImportant is read-only through this bridge build",
    ] {
        let srv = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            match q["op"].as_str() {
                Some("game_state") => json!({"id":id,"ok":true,"result":{"is_live_match":false}}),
                Some("inbox_mark") => json!({"id":id,"ok":false,"error":error}),
                op => panic!("unexpected inbox op {op:?}"),
            }
            .to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        let failed = engine::execute(
            "game_inbox_mark",
            &json!({"action":"important","message_id":"news:73","apply":true}),
        )
        .unwrap_err();
        assert!(failed.to_string().contains(error));
        assert_eq!(
            srv.requests()
                .iter()
                .filter(|q| q["op"] == "inbox_mark")
                .count(),
            1
        );
    }
}
#[test]
fn managed_pool_reads_and_applies_only_to_the_scoped_player() {
    for player in ["João Neves", "Ben White"] {
        let n = Arc::new(AtomicUsize::new(0));
        let seen = n.clone();
        let srv = scripted(move |q| match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let btn = if count(&seen) == 0 {
                    "CallUpToNationalSquadButton"
                } else {
                    "RemoveFromNationalSquadButton"
                };
                fake::find(
                    &[
                        node("0", "NationalPoolTable", "VisualElement", None),
                        node("0/1", "PlayerRow", "VisualElement", None),
                        node(
                            "0/1/1",
                            "primary-text",
                            "SIText",
                            Some(&format!("<link=\"0\">{player}</link>")),
                        ),
                        node("0/1/2", btn, "SIButton", None),
                    ],
                    q,
                )
            }
            "ui_bindings" => json!({"items":[]}),
            "ui_press" => {
                assert_eq!(q["path"], "0/1/2");
                seen.fetch_add(1, Ordering::SeqCst);
                json!({})
            }
            _ => panic!(),
        });
        let _env = BridgeEnv::set(srv.addr());
        let read = engine::execute("game_national_pool_read", &json!({})).unwrap();
        assert_eq!(read["players"], json!([{"name":player}]));
        assert_eq!(count(&n), 0);
        let res = engine::execute(
            "game_national_squad_manage",
            &json!({"action":"call_up","player":player,"apply":true}),
        )
        .unwrap();
        assert_eq!(res["verified"], true);
        assert_eq!(count(&n), 1);
    }
}
#[test]
fn cup_draw_press_requires_bound_event_and_a_new_team_not_a_repaint() {
    for (team, seen_after) in [("Sporting", true), ("Arsenal", false)] {
        let n = Arc::new(AtomicUsize::new(0));
        let presses = n.clone();
        let srv = scripted(move |q| match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let mut xs = vec![
                    node("0", "CupDrawScreen", "VisualElement", None),
                    node("0/1", "DrawResults", "VisualElement", None),
                    node("0/2", "button", "SIButton", Some("X")),
                ];
                if count(&presses) > 0 && seen_after {
                    xs.push(node("0/1/1", "team-name", "SIText", Some(team)))
                }
                fake::find(&xs, q)
            }
            "ui_bindings" => {
                json!({"items":[{"path":"0/2","events":[{"event_name":"EventFmxDrawNextTeam"}]}]})
            }
            "ui_press" => {
                assert_eq!(q["path"], "0/2");
                presses.fetch_add(1, Ordering::SeqCst);
                json!({})
            }
            _ => panic!(),
        });
        let _env = BridgeEnv::set(srv.addr());
        let res = engine::execute("game_cup_draw", &json!({"action":"next_team","apply":true}));
        assert_eq!(res.is_ok(), seen_after);
        assert_eq!(count(&n), 1);
    }
}

#[test]
fn staff_adverts_are_listed_without_apply_and_removal_proves_the_other_rows_survived() {
    for role in ["Preparador", "Coach"] {
        let n = Arc::new(AtomicUsize::new(0));
        let seen = n.clone();
        let srv = scripted(move |q| match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false,"open_panels":["JobCentreCard"]}),
            "ui_find" => {
                let present = count(&seen) == 0;
                let mut nodes = vec![
                    node("0", "JobCentreCard", "VisualElement", None),
                    node("0/0", "CurrentAdvertsList", "VisualElement", None),
                    node(
                        "0/0/1",
                        "ResultCount",
                        "SIText",
                        Some(if present { "2" } else { "1" }),
                    ),
                    node("0/0/3", "AdvertRow", "VisualElement", None),
                    node("0/0/3/1", "advert-title", "SIText", Some("Other")),
                ];
                if present {
                    nodes.extend([
                        node("0/0/2", "AdvertRow", "VisualElement", None),
                        node("0/0/2/1", "advert-title", "SIText", Some(role)),
                        node("0/0/2/2", "RemoveJobAdvertButton", "SIButton", None),
                    ]);
                }
                fake::find(&nodes, q)
            }
            "ui_bindings" => json!({"items":[]}),
            "ui_press" => {
                assert_eq!(q["path"], "0/0/2/2");
                seen.fetch_add(1, Ordering::SeqCst);
                json!({})
            }
            op => panic!("{op}"),
        });
        let _env = BridgeEnv::set(srv.addr());
        let read = engine::execute("game_staff_adverts_manage", &json!({})).unwrap();
        assert_eq!(read["total"], 2);
        assert_eq!(count(&n), 0);
        let done = engine::execute(
            "game_staff_adverts_manage",
            &json!({"action":"remove","advert":role,"apply":true}),
        )
        .unwrap();
        assert_eq!(done["verified"], true);
        assert_eq!(count(&n), 1);
    }
}
#[test]
fn saved_preset_requires_matching_active_name_after_loading() {
    for (name, other_changes) in [
        ("Titulares", false),
        ("Starting eleven", false),
        ("Titulares", true),
    ] {
        let n = Arc::new(AtomicUsize::new(0));
        let seen = n.clone();
        let srv = scripted(move |q| match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => fake::find(
                &[
                    node("0", "TeamSelectionPresets", "VisualElement", None),
                    node("0/1", "PresetRow", "VisualElement", None),
                    node("0/1/1", "preset-name", "SIText", Some(name)),
                    node("0/1/2", "LoadTeamSelectionButton", "SIButton", None),
                    node(
                        "0/3/0",
                        "preset-name",
                        "SIText",
                        Some(if other_changes && count(&seen) != 0 {
                            "X"
                        } else {
                            "Y"
                        }),
                    ),
                    node(
                        "0/2",
                        "CurrentPresetName",
                        "SIText",
                        Some(if count(&seen) == 0 { "Other" } else { name }),
                    ),
                ],
                q,
            ),
            "ui_bindings" => json!({"items": q["paths"].as_array().unwrap().iter()
                .map(|path| json!({"path":path,"events":[]})).collect::<Vec<_>>()}),
            "ui_press" => {
                assert_eq!(q["path"], "0/1/2");
                seen.fetch_add(1, Ordering::SeqCst);
                json!({})
            }
            op => panic!("{op}"),
        });
        let _env = BridgeEnv::set(srv.addr());
        let done = engine::execute(
            "game_team_selection_preset",
            &json!({"action":"load","name":name,"apply":true}),
        );
        if other_changes {
            assert_eq!(done.unwrap_err().code, crate::reply::Code::NotConfirmed);
        } else {
            assert_eq!(done.unwrap()["verified"], true);
        }
        assert_eq!(count(&n), 1);
    }
}
#[test]
fn full_active_tactic_rejects_duplication_before_opening_any_menu() {
    for label in ["Posse de bola", "Possession"] {
        let srv = scripted(move |q| match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => fake::find(
                &[
                    node("0", "tactics-picker", "VisualElement", None),
                    fake::element(
                        "0/0",
                        Some("text"),
                        "SIText",
                        Some("1"),
                        &["number", "active", "tactics-picker"],
                    ),
                    fake::element(
                        "0/1",
                        Some("text"),
                        "SIText",
                        Some(label),
                        &["text-icon", "active", "tactics-picker"],
                    ),
                    fake::element(
                        "0/2",
                        Some("text"),
                        "SIText",
                        Some("2"),
                        &["tactics-picker"],
                    ),
                    fake::element(
                        "0/3",
                        Some("text"),
                        "SIText",
                        Some("3"),
                        &["tactics-picker"],
                    ),
                ],
                q,
            ),
            op => panic!("full slot list must not be touched: {op}"),
        });
        let _env = BridgeEnv::set(srv.addr());
        let err = engine::execute(
            "game_tactic_slot_manage",
            &json!({"action":"duplicate","slot":1,"apply":true}),
        )
        .unwrap_err();
        assert!(err.message.contains("spare slots"), "{}", err.message)
    }
}

#[test]
fn tactic_rename_confirms_the_field_then_the_same_slot_in_both_languages() {
    for (from, to) in [("Posse", "Pressão"), ("Possession", "Press")] {
        let mut phase = 0;
        let mut field = String::from(from);
        let srv = scripted(move |q| match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let mut xs = vec![
                    node("0", "tactics-picker", "VisualElement", None),
                    fake::element(
                        "0/0",
                        Some("text"),
                        "SIText",
                        Some("1"),
                        &["number", "active", "tactics-picker"],
                    ),
                    fake::element(
                        "0/1",
                        Some("text"),
                        "SIText",
                        Some(if phase < 3 { from } else { to }),
                        &["text-icon", "active", "tactics-picker"],
                    ),
                    node("0/2", "tactics-picker-focusser", "SIButton", None),
                ];
                if phase == 1 {
                    xs.extend([
                        node("1", "FloatingElement", "VisualElement", None),
                        node("1/1", "RenameTacticButton", "SIButton", None),
                    ]);
                }
                if phase == 2 {
                    let mut input = node("2/1", "name", "TextField", None);
                    input["value"] = json!(field);
                    xs.extend([
                        node("2", "RenameTacticDialog", "VisualElement", None),
                        input,
                        node("2/2", "ConfirmButton", "SIButton", None),
                    ]);
                }
                fake::find(&xs, q)
            }
            "ui_bindings" => json!({"items":[]}),
            "ui_set_value" => {
                assert_eq!(q["path"], "2/1");
                field = q["value"].as_str().unwrap().into();
                json!({})
            }
            "ui_press" => {
                let path = ["0/2", "1/1", "2/2"][phase];
                assert_eq!(q["path"], path);
                if phase == 2 {
                    assert_eq!(field, to)
                }
                phase += 1;
                json!({})
            }
            op => panic!("{op}"),
        });
        let _env = BridgeEnv::set(srv.addr());
        let out = engine::execute(
            "game_tactic_slot_manage",
            &json!({"action":"rename","slot":1,"new_name":to,"apply":true}),
        )
        .unwrap();
        assert_eq!(out["after"]["tactic"], to);
        assert_eq!(out["after"]["slot"], 1);
        assert_eq!(out["verified"], true);
    }
}
#[test]
fn save_and_rename_confirm_the_exact_text_and_report_the_resulting_preset_list() {
    for (action, old, new, other_changes) in [
        ("save", "", "Onze principal", false),
        ("rename", "Starting XI", "Reserves", false),
        ("save", "", "Starting XI", true),
        ("rename", "Onze inicial", "Reservas", true),
    ] {
        let mut phase = 0;
        let mut field = String::new();
        let srv = scripted(move |q| match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let mut xs = vec![
                    node("0", "TeamSelectionPresets", "VisualElement", None),
                    node("0/0", "SaveTeamSelectionButton", "SIButton", None),
                    node(
                        "0/3/0",
                        "preset-name",
                        "SIText",
                        Some(if other_changes && phase == 2 {
                            "X"
                        } else {
                            "Y"
                        }),
                    ),
                ];
                if !old.is_empty() || phase == 2 {
                    xs.extend([
                        node("0/1", "PresetRow", "VisualElement", None),
                        node(
                            "0/1/0",
                            "preset-name",
                            "SIText",
                            Some(if phase == 2 { new } else { old }),
                        ),
                        node("0/1/2", "RenameTeamSelectionButton", "SIButton", None),
                    ]);
                }
                if phase == 1 {
                    let mut input = node("1/1", "name", "TextField", None);
                    input["value"] = json!(field);
                    xs.extend([
                        node(
                            "1",
                            if action == "save" {
                                "SaveTeamSelectionDialog"
                            } else {
                                "RenameTeamSelectionDialog"
                            },
                            "VisualElement",
                            None,
                        ),
                        input,
                        node("1/2", "ConfirmButton", "SIButton", None),
                    ])
                }
                fake::find(&xs, q)
            }
            "ui_bindings" => json!({"items": q["paths"].as_array().unwrap().iter()
                .map(|path| json!({"path":path,"events":[]})).collect::<Vec<_>>()}),
            "ui_set_value" => {
                assert_eq!(q["path"], "1/1");
                field = q["value"].as_str().unwrap().into();
                json!({})
            }
            "ui_press" => {
                let path = match (phase, action) {
                    (0, "save") => "0/0",
                    (0, "rename") => "0/1/2",
                    (1, _) => "1/2",
                    _ => panic!("duplicate press"),
                };
                assert_eq!(q["path"], path);
                if phase == 1 {
                    assert_eq!(field, new)
                }
                phase += 1;
                json!({})
            }
            op => panic!("{op}"),
        });
        let _env = BridgeEnv::set(srv.addr());
        let mut args = json!({"action":action,"name":if old.is_empty(){new}else{old},"apply":true});
        if action == "rename" {
            args["new_name"] = json!(new)
        }
        let result = engine::execute("game_team_selection_preset", &args);
        if other_changes {
            assert_eq!(result.unwrap_err().code, crate::reply::Code::NotConfirmed);
        } else {
            let result = result.unwrap();
            assert_eq!(result["name"], new);
            assert_eq!(result["verified"], true);
        }
    }
}
