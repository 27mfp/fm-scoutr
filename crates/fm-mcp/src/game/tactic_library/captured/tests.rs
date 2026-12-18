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
    for (line, save, manage, save_button, cancel, failure, receipt) in [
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
        (
            "Gerir formação inicial da equipa",
            "Guardar seleção de equipa",
            "Gerir seleção",
            "Guardar",
            "Cancelar",
            "mixed events",
        ),
        (
            "Manage Team Line-up",
            "Save Team Selection",
            "Manage Selection",
            "Save",
            "Cancel",
            "binding changed",
        ),
        (
            "Manage Team Line-up",
            "Save Team Selection",
            "Manage Selection",
            "Save",
            "Cancel",
            "ambiguous",
        ),
        (
            "Gerir formação inicial da equipa",
            "Guardar seleção de equipa",
            "Gerir seleção",
            "Guardar",
            "Cancelar",
            "missing branch",
        ),
        (
            "Gerir formação inicial da equipa",
            "Guardar seleção de equipa",
            "Gerir seleção",
            "Guardar",
            "Cancelar",
            "two cancel buttons",
        ),
    ]
    .into_iter()
    .map(|(line, save, manage, save_button, cancel, failure)| {
        (line, save, manage, save_button, cancel, failure, "submenu")
    })
    .chain(
        [
            "houston pt",
            "houston en",
            "legacy en",
            "en title wrong role",
            "en title outside manager",
            "wrong title",
            "generic only",
            "two managers",
            "two views",
            "duplicate name",
            "outside view",
            "outside manager",
            "hidden name",
            "concurrent dialog",
            "concurrent editor",
        ]
        .into_iter()
        .map(|receipt| {
            if receipt == "houston en"
                || receipt.ends_with(" en")
                || receipt.starts_with("en title")
            {
                (
                    "Manage Team Line-up",
                    "Save Team Selection",
                    "Manage Selection",
                    "Save",
                    "Cancel",
                    "",
                    receipt,
                )
            } else {
                (
                    "Gerir formação inicial da equipa",
                    "Guardar seleção de equipa",
                    "Gerir selecção",
                    "Guardar",
                    "Cancelar",
                    "",
                    receipt,
                )
            }
        }),
    ) {
        let mut phase = 0;
        let mut saved = false;
        let mut binding_reads = 0;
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
                            if saved && receipt == "submenu" {
                                items.push("My XI")
                            }
                            rows(&mut xs, 1, &items);
                        }
                    }
                    if phase == 4 {
                        let manager = if receipt == "generic only" {
                            "GenericModalDialog"
                        } else {
                            "TacticsManageTeamSelection"
                        };
                        let title = match receipt {
                            "houston en" | "en title wrong role" | "en title outside manager" => {
                                "Manage Team Selection"
                            }
                            "legacy en" => "Manage Selection",
                            "wrong title" => "Confirm overwrite",
                            _ => "Gerir selecção da equipa",
                        };
                        let root = if receipt == "outside manager" {
                            "0/45"
                        } else {
                            "0/14"
                        };
                        xs.extend([
                            el("0/14", manager, "VisualElement", None),
                            el(
                                if receipt == "en title outside manager" {
                                    "0/45/0"
                                } else {
                                    "0/14/0"
                                },
                                if receipt == "houston en" || receipt == "en title outside manager"
                                {
                                    "text"
                                } else {
                                    "title"
                                },
                                "SIText",
                                Some(title),
                            ),
                            el("0/14/4", "buttons-button-primary-default", "SIButton", None),
                        ]);
                        let scroll_ancestors = [
                            "unity-content-container",
                            "unity-content-viewport",
                            "unity-content-and-vertical-scroll-container",
                        ];
                        xs.push(fake::element(
                            &format!("{root}/2/0/0/0"),
                            Some("View"),
                            "VisualElement",
                            None,
                            &scroll_ancestors,
                        ));
                        let row = |index: i32| {
                            fake::element(
                                &if receipt == "outside view" {
                                    format!("{root}/9/{index}")
                                } else {
                                    format!("{root}/2/0/0/0/{index}")
                                },
                                None,
                                "SIText",
                                Some("My XI"),
                                &[
                                    "View",
                                    "unity-content-container",
                                    "unity-content-viewport",
                                    "unity-content-and-vertical-scroll-container",
                                ],
                            )
                        };
                        let mut name = row(0);
                        if receipt == "hidden name" {
                            name["shown"] = json!(false);
                        }
                        xs.push(name);
                        if receipt == "duplicate name" {
                            xs.push(row(1));
                        }
                        if receipt == "two views" {
                            xs.push(fake::element(
                                "0/14/6/0/0/0",
                                Some("View"),
                                "VisualElement",
                                None,
                                &scroll_ancestors,
                            ));
                        }
                        if receipt == "two managers" {
                            xs.push(el("0/21", manager, "VisualElement", None));
                        }
                        if receipt == "concurrent editor" {
                            xs.push(el("0/14/13", "name", "TextField", None));
                        }
                        if receipt == "concurrent dialog" {
                            xs.push(el("0/21", "GenericModalDialog", "VisualElement", None));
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
                            // Same caption/template on the sheet and elsewhere in
                            // this dialog; neither is *this form's* Save action.
                            el("0/2/9", "buttons-button-primary-default", "SIButton", None),
                            el("0/2/9/0", "text", "SIText", Some(save_button)),
                            el(
                                "0/2/8",
                                "buttons-button-secondary-default",
                                "SIButton",
                                None,
                            ),
                            el("0/2/8/0", "text", "SIText", Some(cancel)),
                            el("0/14/3", "buttons-button-primary-default", "SIButton", None),
                            el("0/14/3/0", "text", "SIText", Some(save_button)),
                            el(
                                "0/14/5",
                                if failure == "missing branch" {
                                    "secondary"
                                } else {
                                    "si-visible-primary"
                                },
                                "VisualElement",
                                None,
                            ),
                            // Captured Arsenal modal: each wrapper has the
                            // very same name as the actual button inside it.
                            el(
                                "0/14/5/0",
                                "buttons-button-primary-default",
                                "VisualElement",
                                None,
                            ),
                            el(
                                "0/14/5/0/0",
                                "buttons-button-primary-default",
                                "SIButton",
                                None,
                            ),
                            el("0/14/5/0/0/0", "text", "SIText", Some(save_button)),
                            el(
                                "0/14/5/1",
                                "buttons-button-primary-default",
                                "SIText",
                                Some(save_button),
                            ),
                            el(
                                "0/14/4",
                                "buttons-button-secondary-default",
                                "VisualElement",
                                None,
                            ),
                            el(
                                "0/14/4/0",
                                "buttons-button-secondary-default",
                                "SIButton",
                                None,
                            ),
                            el("0/14/4/0/0", "text", "SIText", Some(cancel)),
                        ]);
                        if failure == "two cancel buttons" {
                            xs.push(el(
                                "0/14/4/1",
                                "buttons-button-secondary-default",
                                "SIButton",
                                None,
                            ));
                            xs.push(el("0/14/4/1/0", "text", "SIText", Some(cancel)));
                        }
                        if failure == "ambiguous" {
                            xs.push(el(
                                "0/14/5/2",
                                "buttons-button-primary-default",
                                "SIButton",
                                None,
                            ));
                            xs.push(el("0/14/5/2/0", "text", "SIText", Some(save_button)));
                        }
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
                    json!({"items":[{"path":"0/14/5/0/0","events":[{"event_name":"EventFmxSaveTeamSelectionConfirm"},{"event_name":"EventFmxSaveTeamSelectionConfirmOverwrite"}]}]})
                }
                "ui_bindings" => {
                    assert_eq!(q["paths"], json!(["0/14/5/0/0"]));
                    binding_reads += 1;
                    let save_event = json!({"event_name":"EventFmxSaveTeamSelectionConfirm"});
                    let events = match failure {
                        "mixed events" => json!([save_event, {"event_name":"EventFmxQuickPick"}]),
                        "binding changed" if binding_reads > 1 => json!([]),
                        "" if line.starts_with("Gerir") => json!([]),
                        _ => json!([save_event]),
                    };
                    json!({"items":[{"path":"0/14/5/0/0","events":events}]})
                }
                "ui_press" => {
                    let p = q["path"].as_str().unwrap();
                    match (phase, p) {
                        (0, "0/2/0") => phase = 1,
                        (1, "0/22/0/4/0") if !line.starts_with("Gerir") => phase = 2,
                        (1, "0/22/0/4/1") if line.starts_with("Gerir") => phase = 2,
                        (2, "0/22/1/0/0") => phase = 3,
                        (2, "0/2/0") if saved && receipt == "submenu" => phase = 0,
                        (2, "0/22/1/1/0") if saved && receipt != "submenu" => phase = 4,
                        (3, "0/14/5/0/0") => {
                            assert_eq!(q["under_named"], "si-visible-primary");
                            assert_eq!(q["expect_type"], "SIButton");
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
            let err = res.unwrap_err();
            if failure == "mixed events" || failure == "binding changed" {
                assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
                assert!(err.message.contains("binding"), "{err:?}");
            }
            if failure == "two cancel buttons" {
                assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
                assert!(
                    err.message
                        .contains("Cancel button on the Save Team Selection modal; found 2")
                );
            }
            assert!(
                srv.requests()
                    .iter()
                    .all(|q| q["op"] != "ui_press" || q["path"] != "0/14/5/0/0")
            );
            if failure == "wrong modal" {
                assert!(srv.requests().iter().all(|q| q["op"] != "ui_set_value"));
            }
        } else {
            let requests = srv.requests();
            for (p, qty) in [
                ("0/14/5/0/0", 1),
                ("0/22/1/1/0", usize::from(receipt != "submenu")),
                ("0/14/4", 0),
            ] {
                assert_eq!(
                    requests
                        .iter()
                        .filter(|q| q["op"] == "ui_press" && q["path"] == p)
                        .count(),
                    qty,
                    "{receipt}: {p}",
                );
            }
            assert_eq!(
                requests
                    .iter()
                    .filter(|q| q["op"] == "ui_set_value")
                    .count(),
                1
            );
            if matches!(
                receipt,
                "submenu" | "houston pt" | "houston en" | "legacy en"
            ) {
                assert_eq!(res.unwrap()["verified"], true, "{receipt}");
            } else {
                let err = res.unwrap_err();
                assert!(!err.retryable && err.next_step.contains("Do not send Save again"));
                assert_eq!(err.code, crate::reply::Code::NotConfirmed, "{receipt}");
            }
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
    // The existing source may stay active after Copy. The inactive
    // destination shows only a number and must never be pressed to read its name.
    for (duplicate, changed, keep_source, transient) in [
        (true, true, false, false),
        (true, true, true, false),
        (false, true, false, false),
        (true, false, false, false),
        (true, false, true, true),
        (false, false, false, false), // unchanged: never report success
        (false, false, false, true),  // one redraw is not a receipt
        (false, true, true, false),   // delayed, typed confirmation (PT)
    ] {
        let delayed = !duplicate && keep_source;
        let mut dialog_queries = 0;
        let mut phase = 0;
        let mut snapshots = 0;
        let srv = ScriptedServer::start(move |s| {
            let q: Value = serde_json::from_str(s).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    if q["type"] == "SIText" {
                        assert!(
                            q["under"].is_string(),
                            "no global text scans for slot writes"
                        );
                    }
                    if phase >= 2 && q["under"] == "0/2" && q["type"] == "SIText" {
                        snapshots += 1;
                    }
                    let done = if delayed {
                        phase == 3
                    } else {
                        phase == 2 && (changed || transient && snapshots == 1)
                    };
                    let current = if !done || (duplicate && keep_source) {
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
                            Some(if !done || (duplicate && keep_source) {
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
                            Some(if keep_source { "3" } else { "2" }),
                            &["tactics-picker"],
                        ));
                    }
                    if delayed && phase == 2 {
                        if q["name"] == "DeleteTacticDialog" {
                            dialog_queries += 1;
                        }
                        if dialog_queries >= 2 {
                            xs.push(el("0/8", "DeleteTacticDialog", "VisualElement", None));
                            xs.push(el("0/8/0", "text", "SIText", Some("4-4-2")));
                            xs.push(el("0/8/1", "ConfirmButton", "SIButton", None));
                        }
                    }
                    if phase == 1 {
                        xs.push(el("0/22", "FloatingElement", "VisualElement", None));
                        if duplicate {
                            rows(
                                &mut xs,
                                0,
                                if keep_source {
                                    &["Criar Nova Táctica", "Carregar Táctica", "Copiar Táctica"]
                                } else {
                                    &["Create New Tactic", "Load Tactic", "Copy Tactic"]
                                },
                            )
                        } else if delayed {
                            rows(&mut xs, 0, &["Guardar", "Carregar...", "Limpar espaço"])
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
                "ui_press_copy_tactic_source" if q["probe"] == true => {
                    assert!(duplicate && phase == 0);
                    json!({"capability": COPY_SOURCE_CAPABILITY, "supported": true})
                }
                "ui_bindings" => json!({"items":[]}),
                "ui_press" => {
                    if delayed && phase == 2 {
                        assert_eq!(q["path"], "0/8/1");
                        assert!(dialog_queries >= 2);
                    } else if phase == 0 {
                        assert_eq!(q["path"], if duplicate { "0/2/4" } else { "0/2/3" })
                    } else {
                        assert_eq!(
                            q["exact_text"],
                            if delayed {
                                "Limpar espaço"
                            } else if keep_source {
                                "Copiar Táctica"
                            } else if duplicate {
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
            let receipt = res.unwrap();
            assert_eq!(receipt["verified"], true);
            if duplicate {
                assert_eq!(receipt["destination_slot"], 3);
                assert_eq!(
                    receipt["destination_name"],
                    if keep_source {
                        Value::Null
                    } else {
                        json!("4-4-2 (2)")
                    }
                );
                assert_eq!(receipt["tactic_contents_verified"], false);
            }
        } else {
            let error = res.unwrap_err();
            assert_eq!(error.code, crate::reply::Code::NotConfirmed, "{error:?}");
            assert!(error.next_step.starts_with(if duplicate {
                "Do not repeat Copy Tactic"
            } else {
                "Do not repeat Clear Slot"
            }));
            let details = error.details.unwrap();
            assert_eq!(
                details["step"],
                if duplicate {
                    "Copy Tactic: one stable new destination slot"
                } else {
                    "Clear Slot: stable removal of the requested slot"
                }
            );
            assert_eq!(details["last_observed"]["slots"], json!([1, 2]));
            assert_eq!(details["verified"], false);
        }
        assert_eq!(
            srv.requests()
                .iter()
                .filter(|q| q["op"] == "ui_press")
                .count(),
            if delayed { 3 } else { 2 }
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

#[test]
fn a_copy_needs_one_new_destination_and_cannot_relabel_or_replace_the_source() {
    for name in ["Posse", "Possession"] {
        let before = json!({"slot": 1, "tactic": name, "slots": [1,2]});
        for (active, label, slots, expected) in [
            (1, name.to_string(), vec![1, 2, 3], Some(3)),
            (3, format!("{name} (2)"), vec![1, 2, 3], Some(3)),
            (1, name.to_string(), vec![1, 2], None),
            (1, name.to_string(), vec![1, 3], None),
            (2, name.to_string(), vec![1, 2, 3], None),
            (1, format!("Not {name}"), vec![1, 2, 3], None),
            (3, format!("Not {name}"), vec![1, 2, 3], None),
            (1, name.to_string(), vec![1, 2, 2, 3], None),
        ] {
            assert_eq!(
                copy_destination(
                    &before,
                    &json!({"slot":active,"tactic":label,"slots":slots})
                ),
                expected
            );
        }
        let one = json!({"slot":1,"tactic":name,"slots":[1]});
        assert_eq!(
            copy_destination(&one, &json!({"slot":1,"tactic":name,"slots":[1,2,3]})),
            None
        );
    }
}

#[test]
fn captured_manager_already_open_disallows_all_writes() {
    let srv = ScriptedServer::start(move |s| {
        let q: Value = serde_json::from_str(s).unwrap();
        let result = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => fake::find(
                &[
                    el("1", "FullScreenTeamSelection", "Panel", None),
                    el("2", "TacticsManageTeamSelection", "VisualElement", None),
                ],
                &q,
            ),
            other => panic!("read-only evidence does not justify {other}"),
        };
        json!({"id":id_of(s),"ok":true,"result":result}).to_string()
    });
    let _guard = BridgeEnv::set(srv.addr());
    for action in ["save", "load", "rename"] {
        let mut args = json!({"action":action,"name":"My XI","apply":true});
        if action == "rename" {
            args["new_name"] = json!("Only a test");
        }
        let err = engine::execute("game_team_selection_preset", &args).unwrap_err();
        assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
        assert!(err.message.contains("already open"), "{err:?}");
    }
    assert!(
        srv.requests()
            .iter()
            .all(|q| q["op"] != "ui_press" && q["op"] != "ui_set_value")
    );
}

#[test]
fn an_owned_use_selection_row_blocks_same_name_save_without_new_writes() {
    for case in [
        "visible",
        "visible en",
        "case en",
        "near match en",
        "case",
        "late",
        "duplicate rows",
        "bare legacy name",
        "partial",
        "unrelated",
        "near match",
        "empty menu",
    ] {
        let en = case.ends_with(" en");
        let mut phase = 0;
        let mut submenu_reads = 0;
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
                                "DropdownMode",
                                "SpeakToActionsVisible-QuickPick",
                            ],
                        ),
                        el("0/30/0", "text", "SIText", Some("Usar selecção B-PT-02")),
                    ];
                    if phase == 1 || phase == 2 {
                        xs.push(el("0/22", "FloatingElement", "VisualElement", None));
                        rows(
                            &mut xs,
                            0,
                            &[if en {
                                "Manage Team Line-up"
                            } else {
                                "Gerir formação inicial da equipa"
                            }],
                        );
                    }
                    if phase == 2 {
                        if q["under"] == "0/22" && q["type"] == "DropdownRow" {
                            submenu_reads += 1;
                        }
                        rows(
                            &mut xs,
                            1,
                            if en {
                                &["Save Team Selection", "Manage Selection"]
                            } else {
                                &["Gravar selecção da equipa", "Gerir selecção"]
                            },
                        );
                        let captions: &[&str] = match case {
                            "visible" | "partial" => &["Usar selecção B-PT-02"],
                            "visible en" => &["Use Selection B-PT-02"],
                            "case en" => &["Use Selection b-pt-02"],
                            "near match en" => &["Use Selection B-PT-021"],
                            "case" => &["Usar selecção b-pt-02"],
                            "duplicate rows" => &["Usar selecção B-PT-02", "Usar selecção B-PT-02"],
                            "late" if submenu_reads >= 5 => &["Usar selecção B-PT-02"],
                            "near match" => &["Usar selecção B-PT-021"],
                            "bare legacy name" => &["B-PT-02"],
                            _ => &[],
                        };
                        for (i, label) in captions.iter().enumerate() {
                            let path = format!("0/22/1/2/1/0/0/0/0/{i}");
                            xs.push(el(&path, "", "DropdownRow", None));
                            xs.push(fake::element(
                                &format!("{path}/1/0/0/0"),
                                Some("text"),
                                "SIText",
                                Some(label),
                                &[
                                    "View",
                                    "unity-content-container",
                                    "unity-content-viewport",
                                    "unity-content-and-vertical-scroll-container",
                                    "floating-element-root",
                                    "FloatingElement",
                                ],
                            ));
                        }
                    }
                    let mut output = fake::find(&xs, &q);
                    if case == "partial"
                        && phase == 2
                        && q["under"] == "0/22"
                        && q["type"] == "DropdownRow"
                    {
                        output["complete"] = json!(false);
                    }
                    output
                }
                "ui_press" => {
                    match (phase, q["path"].as_str().unwrap()) {
                        (0, "0/2/0") => phase = 1,
                        (1, "0/22/0/0/0") => phase = 2,
                        (2, "0/22/1/0/0") => phase = 3,
                        (_, path) => panic!("unexpected press {path}"),
                    }
                    json!({})
                }
                other => panic!("unexpected operation in this fixture: {other}"),
            };
            json!({"id":id_of(s),"ok":true,"result":result}).to_string()
        });
        let _guard = BridgeEnv::set(srv.addr());
        let preview = engine::execute(
            "game_team_selection_preset",
            &json!({"action":"save","name":"B-PT-02"}),
        )
        .unwrap();
        assert_eq!(preview["dry_run"], true);
        assert!(srv.requests().is_empty(), "{case}: preview touched the UI");
        let err = engine::execute(
            "game_team_selection_preset",
            &json!({"action":"save","name":"B-PT-02","apply":true}),
        )
        .unwrap_err();
        let pressed_save = srv
            .requests()
            .iter()
            .any(|q| q["op"] == "ui_press" && q["path"] == "0/22/1/0/0");
        if matches!(
            case,
            "unrelated" | "near match" | "near match en" | "empty menu"
        ) {
            assert!(
                pressed_save,
                "{case} incorrectly treated as a duplicate: {err:?}"
            );
        } else {
            assert!(
                !pressed_save,
                "{case}: opened a Save editor without a safe visible name"
            );
        }
        if case != "partial" && !pressed_save {
            assert_eq!(
                err.code,
                crate::reply::Code::PreconditionFailed,
                "{case}: {err:?}"
            );
            assert!(err.message.contains("overwrite refused"), "{case}: {err:?}");
        }
    }
}

#[test]
fn slot_writes_reject_incomplete_or_ambiguous_picker_before_opening_a_menu() {
    for case in [
        "incomplete",
        "two numbers",
        "two names",
        "replaced",
        "two pickers",
        "incomplete ancestors",
    ] {
        let mut picker_reads = 0;
        let srv = ScriptedServer::start(move |s| {
            let q: Value = serde_json::from_str(s).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    if q["name"] == "tactics-picker" {
                        picker_reads += 1;
                    }
                    let owner = if case == "replaced" && picker_reads > 1 {
                        "1"
                    } else {
                        "0"
                    };
                    let cell = |i, value, branch| {
                        fake::element(
                            &format!("{owner}/{i}"),
                            Some("text"),
                            "SIText",
                            Some(value),
                            &[branch, "active", "tactics-picker"],
                        )
                    };
                    let mut xs = vec![
                        el(owner, "tactics-picker", "Panel", None),
                        cell(0, "1", "number"),
                        cell(1, "Posse", "text-icon"),
                        el(
                            &format!("{owner}/2"),
                            "tactics-picker-focusser",
                            "SIButton",
                            None,
                        ),
                    ];
                    match case {
                        "two numbers" => xs.push(cell(3, "2", "number")),
                        "two names" => xs.push(cell(3, "Press", "text-icon")),
                        "two pickers" => xs.push(el("0/3", "tactics-picker", "Panel", None)),
                        "incomplete ancestors" => xs.push(el("0/3", "text", "SIText", Some("2"))),
                        _ => {}
                    }
                    let mut result = fake::find(&xs, &q);
                    if case == "incomplete" && q["type"] == "SIText" {
                        result["complete"] = json!(false);
                    }
                    result
                }
                "ui_press" => json!({}),
                other => panic!("unexpected bridge op: {other}"),
            };
            json!({"id":id_of(s),"ok":true,"result":result}).to_string()
        });
        let _guard = BridgeEnv::set(srv.addr());
        let res = engine::execute(
            "game_tactic_slot_manage",
            &json!({"action":"duplicate","slot":1,"apply":true}),
        );
        assert!(
            !srv.requests().iter().any(|q| q["op"] == "ui_press"),
            "{case}: menu opened"
        );
        assert_eq!(
            res.unwrap_err().code,
            crate::reply::Code::PreconditionFailed,
            "{case}"
        );
    }
}

#[test]
fn copy_source_submenu_requires_one_exact_current_typed_row() {
    // Relative child 1, captured row/text structure, empty bindings, and the
    // game's own typed controller answer. No fixed live absolute path.
    for (case, expected_presses) in [
        ("ok pt", 3),
        ("ok en", 3),
        ("ok two en source is first rendered", 3),
        ("ok two en source is second rendered", 3),
        ("two legacy bridge", 0),
        ("two wrong capability", 0),
        ("two missing sibling", 2),
        ("two duplicate caption", 2),
        ("two unrelated second list", 2),
        ("two peer drift", 2),
        ("two native refused", 3),
        ("two native receipt stays on source", 3),
        ("two native receipt lacks copy title", 3),
        ("two wrong native row receipt", 3),
        ("ok captured hidden child", 3),
        ("hidden child visible", 2),
        ("hidden child wrong name", 2),
        ("hidden child wrong type", 2),
        ("hidden child unknown", 2),
        ("hidden child wrong path", 2),
        ("hidden child duplicate", 2),
        ("hidden child extra control", 2),
        ("hidden child wrong template", 2),
        ("hidden child unknown visibility", 2),
        ("hidden child drift", 2),
        ("wrong caption", 2),
        ("duplicate", 2),
        ("outside child", 2),
        ("lost parent", 2),
        ("incomplete", 2),
        ("active changed", 2),
        ("picker changed", 2),
        ("row changed", 2),
        ("unexpected dialog", 2),
        ("competing child control", 2),
        ("pre-existing submenu", 0),
        ("uncertain dispatch", 3),
        ("unexpected actuator", 3),
    ] {
        let mut stage = if case == "pre-existing submenu" { 2 } else { 0 };
        let mut child_reads = 0;
        let multi = case.contains("two ");
        let en = multi || case == "ok en";
        let initial_slot = if case == "ok two en source is first rendered" {
            2
        } else {
            1
        };
        let row_index = u8::from(multi) * u8::from(initial_slot == 1);
        let srv = ScriptedServer::start(move |s| {
            let q: Value = serde_json::from_str(s).unwrap();
            let source = if en {
                "4-3-3 DM Wide - Gegenpress"
            } else {
                "4-3-3 MD Com Extremos - Gegenpress"
            };
            let copy = if en { "Copy Tactic" } else { "Copiar Táctica" };
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let picker = if case == "picker changed" && stage == 2 {
                        "0/7"
                    } else {
                        "0/2"
                    };
                    let el_text = |suffix: &str, text: &str, ancestors: &[&str]| {
                        fake::element(
                            &format!("{picker}/{suffix}"),
                            Some("text"),
                            "SIText",
                            Some(text),
                            ancestors,
                        )
                    };
                    let pt_copy_active = stage == 3 && case == "ok captured hidden child";
                    let en_copy_active =
                        stage == 3 && en && case != "two native receipt stays on source";
                    let active = if en_copy_active {
                        3
                    } else if (case == "active changed" && stage == 2) || pt_copy_active {
                        2
                    } else {
                        initial_slot
                    };
                    let copied = format!("{}: {source}", if en { "Copy of" } else { "Cópia de" });
                    let mut xs = vec![
                        el(picker, "tactics-picker", "Panel", None),
                        el_text(
                            "0",
                            &active.to_string(),
                            &["number", "active", "tactics-picker"],
                        ),
                        el_text(
                            "1",
                            if (pt_copy_active || en_copy_active)
                                && case != "two native receipt lacks copy title"
                            {
                                &copied
                            } else {
                                source
                            },
                            &["text-icon", "active", "tactics-picker"],
                        ),
                        fake::element(
                            &format!("{picker}/4"),
                            Some("dropdown-base-no-background"),
                            "SIDropdown",
                            None,
                            &["dropdown", "tactics-picker", "Header"],
                        ),
                    ];
                    if multi {
                        for i in [1, 2].into_iter().filter(|slot| *slot != active) {
                            xs.push(el_text(
                                &format!("6/{i}"),
                                &i.to_string(),
                                &["tactics-picker"],
                            ));
                        }
                        if stage == 3 && active != 3 {
                            xs.push(el_text("6/3", "3", &["tactics-picker"]));
                        }
                    } else if stage == 3 && case != "uncertain dispatch" {
                        xs.push(el_text(
                            "6",
                            if pt_copy_active || en_copy_active {
                                "1"
                            } else {
                                "2"
                            },
                            &["tactics-picker"],
                        ));
                    }
                    if stage == 1 || stage == 2 {
                        xs.push(el("0/22", "FloatingElement", "VisualElement", None));
                        let (create, load) = if en {
                            ("Create New Tactic", "Load Tactic")
                        } else {
                            ("Criar Nova Táctica", "Carregar Táctica")
                        };
                        if case == "lost parent" && stage == 2 {
                            rows(&mut xs, 0, &[create, copy]);
                        } else {
                            rows(&mut xs, 0, &[create, load, copy]);
                        }
                    }
                    if stage == 2 {
                        let branch = if case == "outside child" { 3 } else { 1 };
                        let child = format!("0/22/{branch}/0/1/0/0/0/0");
                        // The first two snapshots match. A recycled row just
                        // before dispatch must not receive the button press.
                        if q["under"].as_str().is_some_and(|p| p.starts_with(&child))
                            && q["type"].is_null()
                        {
                            child_reads += 1;
                        }
                        let moved = case == "row changed" && child_reads >= 3;
                        let ancestors = [
                            "View",
                            "unity-content-container",
                            "unity-content-viewport",
                            "unity-content-and-vertical-scroll-container",
                            "floating-element-root",
                            "FloatingElement",
                            "MainUIDocument-container",
                            "DefaultLayerSettings",
                        ];
                        let captured_hidden = multi
                            || case == "ok captured hidden child"
                            || case.starts_with("hidden child ");
                        let row = |parent: &str, i: u8, caption| {
                            let path = format!("{parent}/{i}");
                            let mut root =
                                fake::element(&path, None, "DropdownRow", None, &ancestors);
                            let mut label_ancestors = vec!["BindingExpect"];
                            label_ancestors.extend(ancestors);
                            let mut caption_node = fake::element(
                                &format!("{path}/1/0/0/0/0/1"),
                                Some("text"),
                                "SIText",
                                Some(caption),
                                &label_ancestors,
                            );
                            if captured_hidden {
                                root["children"] = json!(5);
                                root["classes"] = if case == "hidden child wrong template" {
                                    json!(["streamed-list-view-item"])
                                } else {
                                    json!([
                                        "sub-dropdown-content-container",
                                        "streamed-list-view-item",
                                        "streamed-list-view__row--interactable",
                                        "virtualised-list__item",
                                        "navigatable-no-cursor",
                                        "row-direction-normal",
                                        "align-items-center",
                                        "virtualised-list__item--single"
                                    ])
                                };
                                caption_node["classes"] = json!([
                                    "sitext",
                                    "body-md",
                                    "content-no-wrap",
                                    "content-ellipsis",
                                    "sitext-hover-cursor",
                                    "margin-left-global-gap-small"
                                ]);
                            }
                            [root, caption_node]
                        };
                        let index = if multi { row_index } else { u8::from(moved) };
                        let caption = if case == "wrong caption" {
                            "Gegenpress other"
                        } else {
                            source
                        };
                        xs.extend(row(&child, index, caption));
                        if captured_hidden && !(case == "hidden child drift" && child_reads >= 3) {
                            let slot = if case == "hidden child wrong path" {
                                "4"
                            } else {
                                "3"
                            };
                            let name = if matches!(
                                case,
                                "hidden child wrong name" | "hidden child unknown"
                            ) {
                                "OtherDropdown"
                            } else {
                                "ChildDropdown"
                            };
                            let kind = if matches!(
                                case,
                                "hidden child wrong type" | "hidden child unknown"
                            ) {
                                "VisualElement"
                            } else {
                                "SIDropdown"
                            };
                            let mut control = fake::element(
                                &format!("{child}/{index}/{slot}"),
                                Some(name),
                                kind,
                                None,
                                &ancestors,
                            );
                            control["button"] = json!(false);
                            control["shown"] = json!(case == "hidden child visible");
                            if case == "hidden child unknown visibility" {
                                control.as_object_mut().unwrap().remove("shown");
                            }
                            xs.push(control.clone());
                            if case == "hidden child duplicate" {
                                xs.push(control);
                            }
                            if case == "hidden child extra control" {
                                control = fake::element(
                                    &format!("{child}/{index}/4"),
                                    Some("AnotherControl"),
                                    "SIDropdown",
                                    None,
                                    &ancestors,
                                );
                                control["shown"] = json!(false);
                                xs.push(control);
                            }
                        }
                        if case == "duplicate" {
                            xs.extend(row(&child, 2, source));
                        }
                        if multi && case != "two missing sibling" {
                            let other_parent = if case == "two unrelated second list" {
                                "0/22/1/1/1/0/0/0/0"
                            } else {
                                &child
                            };
                            let other_caption = if case == "two duplicate caption" {
                                source
                            } else if case == "two peer drift" && child_reads >= 3 {
                                "Recycled sibling"
                            } else {
                                "Another named tactic"
                            };
                            xs.extend(row(other_parent, 1 - index, other_caption));
                        }
                        if case == "unexpected dialog" {
                            xs.push(el("0/3", "GenericModalDialog", "Panel", None));
                        }
                        if case == "competing child control" {
                            xs.push(el(
                                &format!("{child}/{index}/9"),
                                "ChildDropdown",
                                "SIDropdown",
                                None,
                            ));
                        }
                    }
                    let mut reply = fake::find(&xs, &q);
                    if case == "incomplete"
                        && stage == 2
                        && q["under"] == "0/22"
                        && q["type"] == "SIText"
                    {
                        reply["complete"] = json!(false);
                    }
                    reply
                }
                "ui_bindings" => json!({"items":[]}),
                "ui_press_copy_tactic_source" if q["probe"] == true => {
                    assert!(multi && stage == 0, "probe must precede all menu dispatch");
                    if case == "two legacy bridge" {
                        return json!({"id":id_of(s),"ok":false,"error":"unknown op"}).to_string();
                    }
                    json!({"supported":true,"capability":if case == "two wrong capability" {
                        "other-protocol"
                    } else {
                        COPY_SOURCE_CAPABILITY
                    }})
                }
                "ui_press_copy_tactic_source" => {
                    assert!(multi && stage == 2, "one two-source native dispatch only");
                    assert_eq!(q["picker_path"], "0/2");
                    assert_eq!(q["menu_path"], "0/22");
                    assert_eq!(q["view_path"], "0/22/1/0/1/0/0/0/0");
                    assert_eq!(q["source"], source);
                    assert_eq!(q["slots"], json!([1, 2]));
                    assert_eq!(q["active_slot"], initial_slot);
                    let rows = q["rows"].as_array().unwrap();
                    assert_eq!(rows.len(), 2);
                    let matching: Vec<_> =
                        rows.iter().filter(|row| row["caption"] == source).collect();
                    assert_eq!(matching.len(), 1);
                    let row_path = format!("0/22/1/0/1/0/0/0/0/{row_index}");
                    assert_eq!(matching[0]["path"], row_path);
                    assert_eq!(matching[0]["label_path"], format!("{row_path}/1/0/0/0/0/1"));
                    stage += 1;
                    if case == "two native refused" {
                        return json!({"id":id_of(s),"ok":false,"error":"exact raw caption changed"}).to_string();
                    }
                    json!({"capability":COPY_SOURCE_CAPABILITY, "via":"NavigationSubmitEvent",
                        "control":"self", "row_path":if case == "two wrong native row receipt" { "0/23" } else { &row_path }})
                }
                "ui_press" => {
                    assert!(stage < 3, "{case}: never resend");
                    match stage {
                        0 => assert_eq!(q["path"], "0/2/4"),
                        1 => assert_eq!(q["exact_text"], copy),
                        2 => {
                            assert!(
                                !multi,
                                "never press two-source text or row through generic UI"
                            );
                            assert_eq!(q["path"], "0/22/1/0/1/0/0/0/0/0");
                            assert_eq!(q["expect_type"], "DropdownRow");
                            assert_eq!(q["under_named"], "floating-element-root");
                            assert!(q["exact_text"].is_null());
                            assert!(q["submit_event"].is_null());
                        }
                        _ => unreachable!(),
                    }
                    stage += 1;
                    if case == "unexpected actuator" {
                        json!({"via":"SIButton.Invoke","control":"descendant"})
                    } else {
                        json!({"via":"NavigationSubmitEvent","control":"self"})
                    }
                }
                other => panic!("unexpected {other}"),
            };
            json!({"id":id_of(s),"ok":true,"result":result}).to_string()
        });
        let _guard = BridgeEnv::set(srv.addr());
        let reply = engine::execute(
            "game_tactic_slot_manage",
            &json!({
                "action":"duplicate","slot":initial_slot,"apply":true
            }),
        );
        if case.starts_with("ok ") {
            let data = reply.unwrap_or_else(|err| panic!("{case}: {err:?}"));
            assert_eq!(
                data["before"]["slots"],
                if multi { json!([1, 2]) } else { json!([1]) }
            );
            assert_eq!(data["destination_slot"], if en { 3 } else { 2 });
            assert_eq!(data["verified"], true);
            if en {
                assert_eq!(
                    data["after"]["slots"],
                    if multi {
                        json!([1, 2, 3])
                    } else {
                        json!([1, 3])
                    }
                );
                assert_eq!(data["after"]["slot"], 3);
                assert_eq!(
                    data["destination_name"],
                    "Copy of: 4-3-3 DM Wide - Gegenpress"
                );
            }
            if case == "ok captured hidden child" {
                assert_eq!(data["after"]["slots"], json!([1, 2]));
                assert_eq!(data["after"]["slot"], 2);
                assert_eq!(
                    data["destination_name"],
                    "Cópia de: 4-3-3 MD Com Extremos - Gegenpress"
                );
            }
            assert_eq!(data["tactic_contents_verified"], false);
        } else {
            let err = reply.unwrap_err();
            assert!(!err.retryable, "{case}: {err:?}");
        }
        assert_eq!(
            srv.requests()
                .iter()
                .filter(
                    |q| q["op"] == "ui_press" || (q["op"] == COPY_SOURCE_OP && q["probe"] != true)
                )
                .count(),
            expected_presses,
            "{case}"
        );
    }
}

#[test]
fn localized_copy_caption_verifies_only_new_active_slot_with_exact_source_title() {
    let source = "4-3-3 MD Com Extremos - Gegenpress";
    let before = json!({"slot": 1, "tactic":source, "slots":[1]});
    for (active, name, slots, expected) in [
        (2, format!("Cópia de: {source}"), vec![1, 2], Some(2)),
        (3, format!("Cópia de: {source}"), vec![1, 3], Some(3)),
        (2, source.to_string(), vec![1, 2], Some(2)),
        (2, format!("{source} (2)"), vec![1, 2], Some(2)),
        (1, source.to_string(), vec![1, 2], Some(2)),
        (1, format!("Cópia de: {source}"), vec![1, 2], None),
        (2, format!("Cópia de: {source}"), vec![2], None),
        (2, format!("Cópia de: {source}"), vec![1, 2, 3], None),
        (
            2,
            "Cópia de: Outro Gegenpress".to_string(),
            vec![1, 2],
            None,
        ),
        (2, format!("Cópia de: {source} (2)"), vec![1, 2], None),
        (2, format!("Cópia de:: {source}"), vec![1, 2], None),
        (2, format!("Cópia de:  {source}"), vec![1, 2], None),
        (2, format!("Copia de: {source}"), vec![1, 2], None),
        (2, format!("Copy of: {source}"), vec![1, 2], Some(2)),
        (2, format!("Copy of:: {source}"), vec![1, 2], None),
        (2, format!("Copy of:  {source}"), vec![1, 2], None),
        (2, format!("Copy of {source}"), vec![1, 2], None),
        (2, format!("copy of: {source}"), vec![1, 2], None),
        (2, "Copy of: Another tactic".to_string(), vec![1, 2], None),
        (1, format!("Copy of: {source}"), vec![1, 2], None),
        (2, format!("Copy of: {source}"), vec![2], None),
        (2, format!("Qualquer Cópia de: {source}"), vec![1, 2], None),
    ] {
        let after = json!({"slot":active, "tactic":name, "slots":slots});
        assert_eq!(copy_destination(&before, &after), expected, "{after}");
    }
}

#[test]
fn clear_slot_generic_modal_confirms_captured_en_and_pt_and_refuses_unknown_modal() {
    for (lang, menu_labels, title, desc, confirm_lbl, cancel_lbl, should_confirm) in [
        (
            "en",
            vec!["Save", "Load...", "Clear Slot"],
            "Are you sure you want to delete this tactic?",
            "Deleting a tactic is irreversible.",
            "Confirm",
            "Cancel",
            true,
        ),
        (
            "pt",
            vec!["Gravar", "Carregar...", "Limpar espaço"],
            "Tem a certeza que quer eliminar esta táctica?",
            "Não pode anular a acção de eliminação de uma táctica.",
            "Confirmar",
            "Cancelar",
            true,
        ),
        (
            "wrong title",
            vec!["Save", "Load...", "Clear Slot"],
            "Overwrite existing tactic file?",
            "Deleting a tactic is irreversible.",
            "Confirm",
            "Cancel",
            false,
        ),
        (
            "mixed locale",
            vec!["Save", "Load...", "Clear Slot"],
            "Are you sure you want to delete this tactic?",
            "Não pode anular a acção de eliminação de uma táctica.",
            "Confirm",
            "Cancel",
            false,
        ),
    ] {
        let mut phase = 0u8;
        let srv = ScriptedServer::start(move |s| {
            let q: Value = serde_json::from_str(s).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match": false}),
                "ui_bindings" => json!({"items": []}),
                "ui_find" => {
                    let deleted = phase >= 3;
                    let mut xs = vec![
                        el("0/2", "tactics-picker", "TemplateContainer", None),
                        fake::element(
                            "0/2/0",
                            None,
                            "SIText",
                            Some(if deleted { "2" } else { "3" }),
                            &["number", "active", "tactics-picker"],
                        ),
                        fake::element(
                            "0/2/1",
                            Some("text"),
                            "SIText",
                            Some(if deleted { "4-3-3" } else { "4-4-2" }),
                            &["text-icon", "active", "tactics-picker"],
                        ),
                        fake::element("0/2/2", None, "SIText", Some("1"), &["tactics-picker"]),
                        fake::element(
                            "0/2/3",
                            Some("dropdown"),
                            "SIDropdown",
                            None,
                            &["tactics-picker-focusser", "active", "tactics-picker"],
                        ),
                    ];
                    if !deleted {
                        xs.push(fake::element(
                            "0/2/4",
                            None,
                            "SIText",
                            Some("2"),
                            &["tactics-picker"],
                        ));
                    }
                    if phase == 1 {
                        xs.push(el("0/22", "FloatingElement", "VisualElement", None));
                        rows(&mut xs, 0, &menu_labels);
                    }
                    if phase == 2 {
                        xs.extend([
                            el("0/15/0", "GenericModalDialog", "Panel", None),
                            el("0/15/0/0", "dialog-title", "SIText", Some(title)),
                            el("0/15/0/1", "dialog-description", "SIText", Some(desc)),
                            el("0/15/0/2", "si-visible-secondary", "VisualElement", None),
                            el(
                                "0/15/0/2/0",
                                "buttons-button-secondary-default",
                                "SIButton",
                                None,
                            ),
                            el("0/15/0/2/0/0", "text", "SIText", Some(cancel_lbl)),
                            el("0/15/0/3", "si-visible-primary", "VisualElement", None),
                            el(
                                "0/15/0/3/0",
                                "buttons-button-primary-default",
                                "SIButton",
                                None,
                            ),
                            el("0/15/0/3/0/0", "text", "SIText", Some(confirm_lbl)),
                        ]);
                    }
                    fake::find(&xs, &q)
                }
                "ui_press" => {
                    match phase {
                        0 => assert_eq!(q["path"], "0/2/3"),
                        1 => {
                            assert_eq!(q["under_named"], "FloatingElement");
                            assert_eq!(q["expect_type"], "SIText");
                        }
                        2 => {
                            assert!(should_confirm, "must not confirm unknown modal ({lang})");
                            assert_eq!(q["path"], "0/15/0/3/0");
                            assert_eq!(q["under_named"], "si-visible-primary");
                            assert_eq!(q["expect_type"], "SIButton");
                        }
                        _ => panic!("unexpected ui_press in phase {phase}"),
                    }
                    phase += 1;
                    json!({})
                }
                other => panic!("unexpected op {other}"),
            };
            json!({"id": id_of(s), "ok": true, "result": result}).to_string()
        });
        let _guard = BridgeEnv::set(srv.addr());
        let res = engine::execute(
            "game_tactic_slot_manage",
            &json!({"slot": 3, "action": "delete", "apply": true}),
        );
        if should_confirm {
            let v = res.unwrap_or_else(|e| panic!("{lang}: {e:?}"));
            assert_eq!(v["verified"], true, "{lang}");
            assert_eq!(v["changed"], true, "{lang}");
            assert_eq!(v["after"]["slots"], json!([1, 2]), "{lang}");
            assert_eq!(
                srv.requests()
                    .iter()
                    .filter(|q| q["op"] == "ui_press")
                    .count(),
                3,
                "{lang}"
            );
        } else {
            let e = res.unwrap_err();
            assert_eq!(e.code, crate::reply::Code::NotConfirmed, "{lang}: {e:?}");
            assert_eq!(
                e.details.as_ref().unwrap()["confirmation_sent"],
                false,
                "{lang}"
            );
            assert_eq!(
                srv.requests()
                    .iter()
                    .filter(|q| q["op"] == "ui_press")
                    .count(),
                2,
                "{lang}"
            );
        }
    }
}

#[test]
fn captured_manager_rename_updates_name_and_closes_in_en_and_pt() {
    for (lang, manage_line, save_xi, manage_xi, mgr_title, ren_btn, ren_title, cancel_lbl) in [
        (
            "en",
            "Manage Team Line-up",
            "Save Team Selection",
            "Manage Selection",
            "Manage Team Selection",
            "Rename",
            "Rename Team Selection",
            "Cancel",
        ),
        (
            "pt",
            "Gerir formação inicial da equipa",
            "Gravar selecção da equipa",
            "Gerir selecção",
            "Gerir selecção da equipa",
            "Renomear",
            "Renomear selecção da equipa",
            "Cancelar",
        ),
    ] {
        // phase: 0=sheet, 1=QP menu, 2=Manage submenu, 3=MTS open (unselected),
        // 4=row selected (Rename enabled), 5=Rename modal open, 6=renamed in MTS, 7=MTS closed
        let mut phase = 0u8;
        let mut field_val = "Old XI".to_string();
        let srv = ScriptedServer::start(move |s| {
            let q: Value = serde_json::from_str(s).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match": false}),
                "ui_set_value" => {
                    assert_eq!(phase, 5);
                    assert_eq!(q["path"], "0/15/1/2/0");
                    field_val = q["value"].as_str().unwrap().to_owned();
                    json!({})
                }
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
                                "DropdownMode",
                                "SpeakToActionsVisible-QuickPick",
                            ],
                        ),
                    ];
                    if phase == 1 || phase == 2 {
                        xs.push(el("0/22", "FloatingElement", "VisualElement", None));
                        rows(&mut xs, 0, &[manage_line]);
                    }
                    if phase == 2 {
                        rows(&mut xs, 1, &[save_xi, manage_xi]);
                    }
                    if matches!(phase, 3..=6) {
                        let scroll = [
                            "unity-content-container",
                            "unity-content-viewport",
                            "unity-content-and-vertical-scroll-container",
                        ];
                        xs.extend([
                            el("0/15/0", "TacticsManageTeamSelection", "Panel", None),
                            el("0/15/0/0", "text", "SIText", Some(mgr_title)),
                            fake::element("0/15/0/1", Some("View"), "VisualElement", None, &scroll),
                            fake::element(
                                "0/15/0/1/0",
                                Some("text"),
                                "SIText",
                                Some(if phase == 6 { "New XI" } else { "Old XI" }),
                                &[
                                    "View",
                                    "unity-content-container",
                                    "unity-content-viewport",
                                    "unity-content-and-vertical-scroll-container",
                                ],
                            ),
                            el("0/15/0/2", "button-primary-label", "SIButton", None),
                            el("0/15/0/2/0", "label", "SIText", Some("Ok")),
                        ]);
                        let mut rename_b = el(
                            "0/15/0/3",
                            "button-secondary-leading-icon-label",
                            "SIButton",
                            None,
                        );
                        rename_b["enabled"] = json!(phase >= 4);
                        xs.push(rename_b);
                        xs.push(el("0/15/0/3/0", "label", "SIText", Some(ren_btn)));
                    }
                    if phase == 5 {
                        let mut tf = el("0/15/1/2/0", "name", "TextField", None);
                        tf["value"] = json!(field_val);
                        xs.extend([
                            el("0/15/1", "GenericModalDialog", "Panel", None),
                            el("0/15/1/0", "dialog-title", "SIText", Some(ren_title)),
                            el("0/15/1/2", "editor", "BindableTextEditBox", None),
                            tf,
                            el("0/15/1/3", "si-visible-secondary", "VisualElement", None),
                            el(
                                "0/15/1/3/0",
                                "buttons-button-secondary-default",
                                "SIButton",
                                None,
                            ),
                            el("0/15/1/3/0/0", "text", "SIText", Some(cancel_lbl)),
                            el("0/15/1/4", "si-visible-primary", "VisualElement", None),
                            el(
                                "0/15/1/4/0",
                                "buttons-button-primary-default",
                                "SIButton",
                                None,
                            ),
                            el("0/15/1/4/0/0", "text", "SIText", Some("Ok")),
                        ]);
                    }
                    fake::find(&xs, &q)
                }
                "ui_press" => {
                    match phase {
                        0 => assert_eq!(q["path"], "0/2/0"),
                        1 => assert_eq!(q["exact_text"], manage_line),
                        2 => assert_eq!(q["exact_text"], manage_xi),
                        3 => {
                            assert_eq!(q["path"], "0/15/0/1/0");
                            assert_eq!(q["exact_text"], "Old XI");
                        }
                        4 => assert_eq!(q["path"], "0/15/0/3"),
                        5 => {
                            assert_eq!(q["path"], "0/15/1/4/0");
                            assert_eq!(q["under_named"], "si-visible-primary");
                        }
                        6 => assert_eq!(q["path"], "0/15/0/2"),
                        _ => panic!("unexpected ui_press in phase {phase}"),
                    }
                    phase += 1;
                    json!({})
                }
                other => panic!("unexpected op {other}"),
            };
            json!({"id": id_of(s), "ok": true, "result": result}).to_string()
        });
        let _guard = BridgeEnv::set(srv.addr());
        let res = engine::execute(
            "game_team_selection_preset",
            &json!({"action": "rename", "name": "Old XI", "new_name": "New XI", "apply": true}),
        )
        .unwrap_or_else(|e| panic!("{lang}: {e:?}"));
        assert_eq!(res["verified"], true, "{lang}");
        assert_eq!(res["changed"], true, "{lang}");
        assert_eq!(res["previous"], "Old XI", "{lang}");
        assert_eq!(res["name"], "New XI", "{lang}");
        assert_eq!(res["manager_closed"], true, "{lang}");
    }
}

#[test]
fn use_selection_submenu_load_verifies_lineup_readback_in_en_and_pt() {
    for (lang, manage_line, save_xi, manage_xi, use_row, changed) in [
        (
            "en changed",
            "Manage Team Line-up",
            "Save Team Selection",
            "Manage Selection",
            "Use Selection First XI",
            true,
        ),
        (
            "pt changed",
            "Gerir formação inicial da equipa",
            "Gravar selecção da equipa",
            "Gerir selecção",
            "Usar selecção First XI",
            true,
        ),
        (
            "en idempotent",
            "Manage Team Line-up",
            "Save Team Selection",
            "Manage Selection",
            "Use Selection First XI",
            false,
        ),
    ] {
        let mut phase = 0u8;
        let srv = ScriptedServer::start(move |s| {
            let q: Value = serde_json::from_str(s).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match": false}),
                "squad_read" => {
                    let mut people = Vec::new();
                    let start = if changed && phase < 3 { 1 } else { 0 };
                    for i in start..11 {
                        people.push(json!({"selection_index": i, "person": format!("p:{i}")}));
                    }
                    json!({"people": people})
                }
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
                                "DropdownMode",
                                "SpeakToActionsVisible-QuickPick",
                            ],
                        ),
                    ];
                    if phase == 1 || phase == 2 {
                        xs.push(el("0/22", "FloatingElement", "VisualElement", None));
                        rows(&mut xs, 0, &[manage_line]);
                    }
                    if phase == 2 {
                        rows(&mut xs, 1, &[save_xi, manage_xi]);
                        xs.push(el("0/22/1/2/1/0/0/0/0/0", "", "DropdownRow", None));
                        xs.push(fake::element(
                            "0/22/1/2/1/0/0/0/0/0/1/0/0/0",
                            Some("text"),
                            "SIText",
                            Some(use_row),
                            &["DropdownRow", "FloatingElement"],
                        ));
                    }
                    fake::find(&xs, &q)
                }
                "ui_press" => {
                    match phase {
                        0 => assert_eq!(q["path"], "0/2/0"),
                        1 => assert_eq!(q["exact_text"], manage_line),
                        2 => {
                            assert_eq!(q["exact_text"], use_row);
                            assert_eq!(q["under_named"], "FloatingElement");
                        }
                        _ => panic!("unexpected ui_press in phase {phase}"),
                    }
                    phase += 1;
                    json!({})
                }
                other => panic!("unexpected op {other}"),
            };
            json!({"id": id_of(s), "ok": true, "result": result}).to_string()
        });
        let _guard = BridgeEnv::set(srv.addr());
        let res = engine::execute(
            "game_team_selection_preset",
            &json!({"action": "load", "name": "First XI", "apply": true}),
        )
        .unwrap_or_else(|e| panic!("{lang}: {e:?}"));
        assert_eq!(res["verified"], true, "{lang}");
        assert_eq!(res["changed"], changed, "{lang}");
        assert_eq!(res["lineup_changed"], changed, "{lang}");
        assert_eq!(res["pitch_filled"], 11, "{lang}");
    }
}

mod rename_guards;
