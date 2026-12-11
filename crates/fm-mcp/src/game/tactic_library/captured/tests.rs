use super::*;
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake,
    },
};
fn el(path: &str, name: &str, ty: &str, text: Option<&str>) -> Value {
    fake::element(path, Some(name), ty, text, &[])
}
fn rows(xs: &mut Vec<Value>, level: u8, labels: &[&str]) {
    for (i, s) in labels.iter().enumerate() {
        let p = format!("0/22/{level}/{i}");
        xs.push(el(&p, "", "DropdownRow", None));
        xs.push(el(&format!("{p}/0"), "text", "SIText", Some(s)));
    }
}
#[test]
fn actual_quick_pick_submenu_and_save_form_have_one_scoped_submit_and_name_receipt() {
    for (line, save, manage, save_button, cancel, failure) in [
        (
            "Manage Team Line-up",
            "Save Team Selection",
            "Manage Selection",
            "Save",
            "Cancel",
            "",
        ),
        (
            "Gerir formação inicial da equipa",
            "Guardar seleção de equipa",
            "Gerir seleção",
            "Guardar",
            "Cancelar",
            "",
        ),
        (
            "Manage Team Line-up",
            "Save Team Selection",
            "Manage Selection",
            "Save",
            "Cancel",
            "wrong modal",
        ),
        (
            "Manage Team Line-up",
            "Save Team Selection",
            "Manage Selection",
            "Save",
            "Cancel",
            "overwrite",
        ),
    ] {
        let mut phase = 0;
        let mut saved = false;
        let mut field = String::new();
        let srv = ScriptedServer::start(move |s| {
            let q: Value = serde_json::from_str(s).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let mut xs = vec![
                        el("0/2", "FullScreenTeamSelection", "Panel", None),
                        fake::element(
                            "0/2/0",
                            Some("dropdown-base-no-background"),
                            "SIDropdown",
                            None,
                            &[
                                "dropdown",
                                "parent-anchor-and-context-shortcuts",
                                "DropdownMode",
                                "SpeakToActionsVisible-QuickPick",
                            ],
                        ),
                        el("0/2/1", "QuickPick", "SIButton", None),
                    ];
                    if phase == 1 || phase == 2 {
                        xs.push(el("0/22", "FloatingElement", "VisualElement", None));
                        rows(
                            &mut xs,
                            0,
                            &[
                                "Quick Pick",
                                "Pick Without Restriction",
                                "Pick Rotated Squad",
                                "Pick Youth Prospects",
                                line,
                                "Pick Roles",
                                "Clear",
                            ],
                        );
                        // A separator and a real ChildDropdown may coexist with
                        // simple rows that the plugin presses via the text cell.
                        xs.push(el("0/22/0/8", "", "DropdownRow", None));
                        if line.starts_with("Gerir") {
                            xs.push(el("0/22/0/4/1", "ChildDropdown", "SIDropdown", None));
                        }
                        if phase == 2 {
                            let mut items = vec![save, manage];
                            if saved {
                                items.push("My XI")
                            }
                            rows(&mut xs, 1, &items);
                        }
                    }
                    if phase == 3 {
                        xs.extend([
                            el("0/14", "GenericModalDialog", "Panel", None),
                            el(
                                "0/14/1",
                                "dialog-title",
                                "SIText",
                                Some(if failure == "wrong modal" {
                                    "Wrong form"
                                } else {
                                    save
                                }),
                            ),
                            el("0/14/2", "editor", "BindableTextEditBox", None),
                            el("0/14/2/0", "name", "TextField", None),
                            el("0/14/3", "buttons-button-primary-default", "SIButton", None),
                            el("0/14/3/0", "text", "SIText", Some(save_button)),
                            el(
                                "0/14/4",
                                "buttons-button-secondary-default",
                                "SIButton",
                                None,
                            ),
                            el("0/14/4/0", "text", "SIText", Some(cancel)),
                        ]);
                        for x in &mut xs {
                            if x["type"] == "TextField" {
                                x["value"] = json!(field)
                            } else if x["name"] == "buttons-button-primary-default" {
                                x["enabled"] = json!(!field.is_empty())
                            }
                        }
                    }
                    fake::find(&xs, &q)
                }
                "ui_set_value" => {
                    assert!(failure != "wrong modal" && phase == 3 && q["path"] == "0/14/2/0");
                    field = q["value"].as_str().unwrap().into();
                    json!({})
                }
                "ui_bindings" if failure == "overwrite" => {
                    json!({"items":[{"path":"0/14/3","events":[{"event_name":"EventFmxSaveTeamSelectionConfirm"},{"event_name":"EventFmxSaveTeamSelectionConfirmOverwrite"}]}]})
                }
                "ui_bindings" => json!({"items":[]}),
                "ui_press" => {
                    let p = q["path"].as_str().unwrap();
                    match (phase, p) {
                        (0, "0/2/0") => phase = 1,
                        (1, "0/22/0/4/0") if !line.starts_with("Gerir") => phase = 2,
                        (1, "0/22/0/4/1") if line.starts_with("Gerir") => phase = 2,
                        (2, "0/22/1/0/0") => phase = 3,
                        (2, "0/2/0") if saved => phase = 0,
                        (3, "0/14/3") => {
                            assert!(failure.is_empty() && !saved && field == "My XI");
                            saved = true;
                            phase = 0
                        }
                        _ => panic!("unexpected {phase}:{p}"),
                    };
                    json!({})
                }
                other => panic!("unexpected {other}"),
            };
            json!({"id":id_of(s),"ok":true,"result":result}).to_string()
        });
        let _guard = BridgeEnv::set(srv.addr());
        let preview = engine::execute(
            "game_team_selection_preset",
            &json!({"action":"save","name":"My XI"}),
        )
        .unwrap();
        assert!(
            srv.requests().iter().all(|q| q["op"] != "ui_press"),
            "{preview}"
        );
        let res = engine::execute(
            "game_team_selection_preset",
            &json!({"action":"save","name":"My XI","apply":true}),
        );
        if !failure.is_empty() {
            assert!(res.is_err());
            assert!(
                srv.requests()
                    .iter()
                    .all(|q| q["op"] != "ui_press" || q["path"] != "0/14/3")
            );
            if failure == "wrong modal" {
                assert!(srv.requests().iter().all(|q| q["op"] != "ui_set_value"));
            }
        } else {
            assert_eq!(res.unwrap()["verified"], true);
        }
    }
}
#[test]
fn copy_and_clear_use_different_dropdowns_and_never_treat_save_as_rename() {
    for (copy, create, load, save, load_file, clear) in [
        (
            "Copy Tactic",
            "Create New Tactic",
            "Load Tactic",
            "Save",
            "Load...",
            "Clear Slot",
        ),
        (
            "Copiar Táctica",
            "Criar Nova Táctica",
            "Carregar Táctica",
            "Guardar",
            "Carregar…",
            "Limpar espaço",
        ),
    ] {
        for active in [true, false] {
            let mut xs = vec![
                el("0", "tactics-picker", "Panel", None),
                fake::element(
                    "0/3",
                    Some("dropdown"),
                    "SIDropdown",
                    None,
                    &[
                        "tactics-picker-focusser",
                        "buttons-hero-toggle-buttons-active",
                        "active",
                        "tactics-picker",
                    ],
                ),
                fake::element(
                    "0/4",
                    Some("dropdown-base-no-background"),
                    "SIDropdown",
                    None,
                    &["dropdown", "tactics-picker", "Header"],
                ),
                el("0/22", "FloatingElement", "VisualElement", None),
            ];
            if active {
                rows(
                    &mut xs,
                    0,
                    &[
                        "Primary Trained Tactic",
                        "Presets...",
                        save,
                        load_file,
                        clear,
                    ],
                );
            } else {
                rows(&mut xs, 0, &[create, load, copy]);
            }
            let srv = ScriptedServer::start(move |s| {
                let q: Value = serde_json::from_str(s).unwrap();
                let result = match q["op"].as_str().unwrap() {
                    "ui_find" => fake::find(&xs, &q),
                    "ui_bindings" => json!({"items":[]}),
                    other => panic!("unexpected {other}"),
                };
                json!({"ok":true,"id":id_of(s),"result":result}).to_string()
            });
            let _guard = BridgeEnv::set(srv.addr());
            let picker = panel(&["tactics-picker"]).unwrap();
            let menu = panel(&["FloatingElement"]).unwrap();
            assert_eq!(slot_opener(&picker, "delete").unwrap().path, "0/3");
            assert_eq!(slot_opener(&picker, "duplicate").unwrap().path, "0/4");
            let (action, other, path) = if active {
                ("delete", "duplicate", "0/22/0/4/0")
            } else {
                ("duplicate", "delete", "0/22/0/2/0")
            };
            assert_eq!(
                unique(slot_choices(&menu, &[], &[], action).unwrap(), "one")
                    .unwrap()
                    .path,
                path
            );
            assert!(slot_choices(&menu, &[], &[], other).unwrap().is_empty());
            if active {
                assert!(slot_choices(&menu, &[], &[], "rename").is_err())
            }
        }
    }
}

#[test]
fn slot_actions_execute_once_and_only_succeed_after_the_picker_changes() {
    for (duplicate, changed) in [(true, true), (false, true), (true, false)] {
        let mut phase = 0;
        let srv = ScriptedServer::start(move |s| {
            let q: Value = serde_json::from_str(s).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let done = phase == 2 && changed;
                    let current = if !done {
                        "2"
                    } else if duplicate {
                        "3"
                    } else {
                        "1"
                    };
                    let mut xs = vec![
                        el("0/2", "tactics-picker", "Panel", None),
                        fake::element(
                            "0/2/0",
                            Some("text"),
                            "SIText",
                            Some(current),
                            &["number", "active", "tactics-picker"],
                        ),
                        fake::element(
                            "0/2/1",
                            Some("text"),
                            "SIText",
                            Some(if !done {
                                "4-4-2"
                            } else if duplicate {
                                "4-4-2 (2)"
                            } else {
                                "4-3-3"
                            }),
                            &["text-icon", "active", "tactics-picker"],
                        ),
                        fake::element(
                            "0/2/3",
                            Some("dropdown"),
                            "SIDropdown",
                            None,
                            &[
                                "tactics-picker-focusser",
                                "buttons-hero-toggle-buttons-active",
                                "active",
                                "tactics-picker",
                            ],
                        ),
                        fake::element(
                            "0/2/4",
                            Some("dropdown-base-no-background"),
                            "SIDropdown",
                            None,
                            &["dropdown", "tactics-picker", "Header"],
                        ),
                    ];
                    if !done || duplicate {
                        xs.push(fake::element(
                            "0/2/6",
                            Some("text"),
                            "SIText",
                            Some("1"),
                            &["tactics-picker"],
                        ));
                    }
                    if done && duplicate {
                        xs.push(fake::element(
                            "0/2/7",
                            Some("text"),
                            "SIText",
                            Some("2"),
                            &["tactics-picker"],
                        ));
                    }
                    if phase == 1 {
                        xs.push(el("0/22", "FloatingElement", "VisualElement", None));
                        if duplicate {
                            rows(
                                &mut xs,
                                0,
                                &["Create New Tactic", "Load Tactic", "Copy Tactic"],
                            )
                        } else {
                            rows(
                                &mut xs,
                                0,
                                &[
                                    "Primary Trained Tactic",
                                    "Presets...",
                                    "Save",
                                    "Load...",
                                    "Clear Slot",
                                ],
                            )
                        }
                    }
                    fake::find(&xs, &q)
                }
                "ui_bindings" => json!({"items":[]}),
                "ui_press" => {
                    assert!(phase < 2);
                    if phase == 0 {
                        assert_eq!(q["path"], if duplicate { "0/2/4" } else { "0/2/3" })
                    } else {
                        assert_eq!(
                            q["exact_text"],
                            if duplicate {
                                "Copy Tactic"
                            } else {
                                "Clear Slot"
                            }
                        );
                        assert_eq!(q["under_named"], "FloatingElement");
                        assert_eq!(q["expect_type"], "SIText");
                    }
                    phase += 1;
                    json!({})
                }
                other => panic!("unexpected {other}"),
            };
            json!({"id":id_of(s),"ok":true,"result":result}).to_string()
        });
        let _guard = BridgeEnv::set(srv.addr());
        let res = engine::execute(
            "game_tactic_slot_manage",
            &json!({"action":if duplicate{"duplicate"}else{"delete"},"slot":2,"apply":true}),
        );
        if changed {
            assert_eq!(res.unwrap()["verified"], true)
        } else {
            assert!(res.is_err())
        }
        assert_eq!(
            srv.requests()
                .iter()
                .filter(|q| q["op"] == "ui_press")
                .count(),
            2
        );
    }
}

#[test]
fn manage_selection_load_requires_its_own_bound_row_and_current_name() {
    for (title, bound) in [
        ("Manage Selection", true),
        ("Gerir seleção", true),
        ("Manage Selection", false),
    ] {
        let mut loaded = false;
        let srv = ScriptedServer::start(move |s| {
            let q: Value = serde_json::from_str(s).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "ui_find" => fake::find(
                    &[
                        el("1", "FullScreenTeamSelection", "Panel", None),
                        fake::element(
                            "1/1",
                            Some("dropdown-base-no-background"),
                            "SIDropdown",
                            None,
                            &[
                                "dropdown",
                                "DropdownMode",
                                "SpeakToActionsVisible-QuickPick",
                            ],
                        ),
                        el("2", "GenericModalDialog", "Panel", None),
                        el("2/0", "dialog-title", "SIText", Some(title)),
                        el(
                            "2/1",
                            "CurrentPresetName",
                            "SIText",
                            Some(if loaded { "My XI" } else { "Previous" }),
                        ),
                        el("2/2", "PresetRow", "VisualElement", None),
                        el("2/2/0", "text", "SIText", Some("My XI")),
                        el("2/2/1", "pick", "SIButton", None),
                    ],
                    &q,
                ),
                "ui_bindings" => {
                    json!({"items":[{"path":"2/2/1","events":[{"event_name":if bound{"EventFmxSelectTeamSelection"}else{"EventFmxQuickPick"}}]}]})
                }
                "ui_press" => {
                    assert!(bound && !loaded && q["path"] == "2/2/1");
                    loaded = true;
                    json!({})
                }
                other => panic!("unexpected {other}"),
            };
            json!({"id":id_of(s),"ok":true,"result":result}).to_string()
        });
        let _guard = BridgeEnv::set(srv.addr());
        let res = preset(&json!({"action":"load","name":"My XI"}));
        if bound {
            assert_eq!(res.unwrap()["verified"], true)
        } else {
            assert!(res.is_err())
        }
        assert_eq!(
            srv.requests()
                .iter()
                .filter(|q| q["op"] == "ui_press")
                .count(),
            usize::from(bound)
        );
    }
}
