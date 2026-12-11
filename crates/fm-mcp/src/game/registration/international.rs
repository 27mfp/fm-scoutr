//! #277: the national deadline is a tool over PortalScreen, not a club registration card.
//! Only use controls owned by the active national tool. Unknown layouts stay read-only.
use super::{CAN_ASK_ASSISTANT, INTERNATIONAL, NAME_TEMPLATE, PLAYER_NAME, REGISTRATION};
use crate::game::{bridge, labels, ui, visible_actions::*};
use crate::reply::{ToolError, ToolResult};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn screen() -> R<ui::Element> {
    let opened = ui::open_panels()?;
    if !opened.iter().any(|s| s == INTERNATIONAL)
        || opened
            .iter()
            .any(|s| s == REGISTRATION || s == crate::game::club::MODAL_DIALOG)
    {
        return Err(unavailable(
            "expected the national registration tool alone, without a competing registration or modal",
        ));
    }
    unique(
        visible(json!({"name":INTERNATIONAL}))?,
        "active InternationalSquadRegistrationTool root",
    )
}
fn buttons(root: &ui::Element, assistant: bool) -> R<Vec<ui::Element>> {
    let q = if assistant {
        json!({"type":"SIButton","under":root.path})
    } else {
        json!({"type":"SIButton","name":"buttons-button-primary-default","under":root.path})
    };
    Ok(visible(q)?
        .into_iter()
        .filter(|b| {
            root.contains(b)
                && if assistant {
                    b.under(CAN_ASK_ASSISTANT)
                } else {
                    b.under("CloseToolOnConfirm") && b.under("Confirm")
                }
        })
        .collect())
}
fn button(root: &ui::Element, assistant: bool) -> R<ui::Element> {
    let b = unique(
        buttons(root, assistant)?,
        if assistant {
            "national assistant selection control (need the live control tree if not exposed)"
        } else {
            "national Confirm / CloseToolOnConfirm button"
        },
    )?;
    Ok(b)
}
#[derive(PartialEq, Clone)]
struct Choice {
    name: String,
    control: ui::Element,
    picked: bool,
}
fn choices(root: &ui::Element) -> R<Vec<Choice>> {
    let scope = visible(json!({"under":root.path,"name":PLAYER_NAME,"type":"SIText"}))?;
    let mut out = vec![];
    for cell in scope.into_iter().filter(|e| {
        root.contains(e)
            && e.under(NAME_TEMPLATE)
            && !e.under("column-headers")
            && !e.under("NationLink")
    }) {
        let Some(name) = ui::plain(&cell) else {
            continue;
        };
        let row = row_for(root, &cell)?;
        let names = visible(json!({"name":PLAYER_NAME,"type":"SIText","under":row.path}))?
            .into_iter()
            .filter(|e| e.under(NAME_TEMPLATE))
            .collect();
        if unique(names, "player identity on the national registration row")? != cell {
            return Err(unavailable("national row was recycled"));
        }
        let cb = unique(
            visible(json!({"type":"SICheckBox","under":row.path}))?,
            "selection checkbox on this player's row",
        )?;
        let picked = match cb.value.as_deref() {
            Some("true") => true,
            Some("false") => false,
            _ => {
                return Err(unavailable(
                    "national registration row has no readable checked state",
                ));
            }
        };
        out.push(Choice {
            name,
            control: cb,
            picked,
        })
    }
    if out.is_empty() {
        return Err(unavailable(
            "the national tool exposes no verifiable player selection rows; inspect its player and selected-state bindings",
        ));
    }
    Ok(out)
}
fn target(xs: &[Choice], name: &str) -> R<Choice> {
    unique(
        xs.iter().filter(|x| x.name == name).cloned().collect(),
        "exact visible player on the national deadline",
    )
}
fn selection(rows: &[Choice]) -> R<BTreeMap<String, bool>> {
    let mut m = BTreeMap::new();
    for row in rows {
        if m.insert(row.name.clone(), row.picked).is_some() {
            return Err(unavailable(
                "duplicate player names in the national selection",
            ));
        }
    }
    Ok(m)
}
// Pin the pending deadline, not inbox index 0 or the surrounding PortalScreen. A completed
// submission must change this same item from responded=false to true; disappearance isn't proof.
fn deadline_title(title: &str) -> bool {
    let n = labels::norm(title);
    n.strip_suffix(" squad to be decided")
        .is_some_and(|s| !s.is_empty())
        || n.strip_prefix("convocatória de ")
            .and_then(|s| s.strip_suffix(" por decidir"))
            .is_some_and(|s| !s.is_empty())
}
fn pending_deadline() -> R<(String, String)> {
    let list = bridge::inbox_list(false, false)?;
    if list["partial"] == true {
        return Err(unavailable(
            "the inbox is partial; cannot uniquely identify the national registration deadline",
        ));
    }
    let candidates = list["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["responded"] == false)
        .filter_map(|m| {
            Some((
                m["id"].as_str()?.to_string(),
                m["title"].as_str()?.to_string(),
            ))
        })
        .filter(|(id, t)| !id.is_empty() && deadline_title(t))
        .collect();
    unique(
        candidates,
        "unanswered national squad deadline with persistent inbox ID",
    )
}
fn responded(id: &str, title: &str) -> R<bool> {
    let list = bridge::inbox_list(false, false)?;
    let xs = list["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["id"] == id)
        .collect::<Vec<_>>();
    Ok(xs.len() == 1 && xs[0]["title"] == title && xs[0]["responded"] == true)
}
fn stable_button(assistant: bool) -> R<ui::Element> {
    let b = button(&screen()?, assistant)?;
    if !b.enabled {
        return Err(unavailable("national registration action is disabled"));
    }
    Ok(b)
}

pub(super) fn run(
    args: &Value,
    names: &[String],
    assistant: bool,
    register: bool,
    apply: bool,
) -> ToolResult {
    if assistant && (!names.is_empty() || !register) {
        return Err(ToolError::invalid(
            "choose either the assistant or explicit national selection changes",
            "Preview one selection mode at a time.",
        ));
    }
    if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
        return Err(unavailable(
            "duplicate player in requested national selection",
        ));
    }
    let root = screen()?;
    let submit = button(&root, false)?;
    let rows = choices(&root)?;
    let mut planned = vec![];
    let mut changes = 0;
    for name in names {
        let x = target(&rows, name)?;
        let changed = x.picked != register;
        if changed && !x.control.enabled {
            return Err(unavailable(format!(
                "the national selection is locked for {name}"
            )));
        }
        planned.push(json!({"name":name,"current_registered":x.picked,"target_registered":register,"will_change":changed}));
        changes += usize::from(changed);
    }
    if assistant {
        let _ = stable_button(true)?;
        changes += 1;
    }
    if !apply {
        return Ok(
            json!({"panel":INTERNATIONAL,"dry_run":true,"applied":false,"planned_count":changes,
            "asked_assistant":if assistant{Some("planned")}else{None},"players":planned,"confirm_available":submit.enabled,"sent":null,
            "scope":"currently rendered selection","next_step":"Review the list and quotas in FM. Apply with the preview's expected count to submit the national squad."}),
        );
    }
    crate::write_guard::check_expect(args, changes, "national squad registration changes")?;
    let (id, title) = pending_deadline()?;
    if assistant {
        let before = selection(&choices(&screen()?)?)?;
        checked_click(|| stable_button(true))?;
        ui::wait_for(
            INTERNATIONAL,
            "a different, non-empty selection after asking the assistant (nothing submitted)",
            || {
                let now = selection(&choices(&screen()?)?)?;
                Ok(
                    (now.keys().eq(before.keys()) && now != before && now.values().any(|x| *x))
                        .then_some(()),
                )
            },
        )?;
    } else {
        for (name, plan) in names.iter().zip(&planned) {
            let reread = || target(&choices(&screen()?)?, name);
            let current = reread()?;
            if plan["current_registered"] != current.picked {
                return Err(unavailable(
                    "a national selection row changed since preview; nothing submitted",
                ));
            }
            if current.picked != register {
                checked_click(|| {
                    let x = reread()?;
                    if x != current {
                        return Err(unavailable("national selection row changed before press"));
                    }
                    Ok(x.control)
                })?;
                ui::wait_for(
                    INTERNATIONAL,
                    "that same player's changed selection (nothing submitted)",
                    || Ok((reread()?.picked == register).then_some(())),
                )?;
            }
        }
        let last = choices(&screen()?)?;
        for name in names {
            if target(&last, name)?.picked != register {
                return Err(unavailable(
                    "requested national selections no longer match; nothing submitted",
                ));
            }
        }
    }
    let ready = selection(&choices(&screen()?)?)?;
    if pending_deadline()? != (id.clone(), title.clone()) {
        return Err(unavailable(
            "the national deadline changed; nothing submitted",
        ));
    }
    checked_click(|| {
        if selection(&choices(&screen()?)?)? != ready {
            return Err(unavailable(
                "the national selection changed before submission",
            ));
        }
        stable_button(false)
    })?;
    verified("international squad submission", || {
        let panels = ui::open_panels()?;
        if panels.iter().any(|p| p == crate::game::club::MODAL_DIALOG) {
            return Err(unavailable(
                "FM opened a confirmation dialog whose national binding has not been verified; review it in FM before retrying",
            ));
        }
        if panels.iter().any(|p| p == INTERNATIONAL) {
            return Ok(None);
        }
        Ok(responded(&id, &title)?.then_some(()))
    })?;
    Ok(
        json!({"panel":INTERNATIONAL,"applied":true,"planned_count":changes,"asked_assistant":assistant,"players":planned,
        "sent":{"confirmed":true,"message_id":id,"title":title,"responded":true}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine,
        game::{
            bridge::tests::{BridgeEnv, ScriptedServer, id_of},
            ui::fake,
        },
    };
    use std::sync::{Arc, Mutex};

    // The issue supplies the screen/confirm identity. Row/assistant bindings here describe
    // verifiable widget semantics, not claims about unrecorded parts of a particular save.
    fn server(mode: &'static str, presses: Arc<Mutex<Vec<String>>>) -> ScriptedServer {
        let mut picked = false;
        let mut sent = false;
        ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec!["PortalScreen", "OverviewTitleBar"];
                    if !sent {
                        panels.push(INTERNATIONAL)
                    }
                    if sent && mode == "unrelated modal" {
                        panels.push(crate::game::club::MODAL_DIALOG)
                    }
                    json!({"phase":"in_game","flow_state":"NeedAction","open_panels":panels,"is_live_match":false})
                }
                "inbox_list" => {
                    let items = if sent && mode == "lost ID" {
                        vec![
                            json!({"id":"news:other","title":"Portugal squad to be decided","responded":true}),
                        ]
                    } else {
                        vec![
                            json!({"id":"news:27","index":if sent{4}else{0},"title":"Portugal squad to be decided","responded":sent && mode!="unresolved"}),
                            json!({"id":"news:s","title":"Suggested Portugal squad","responded":!sent}),
                        ]
                    };
                    json!({"messages":items,"partial":mode=="partial inbox"})
                }
                "ui_find" => {
                    let mut xs = vec![
                        fake::element("0/card", Some(INTERNATIONAL), "VisualElement", None, &[]),
                        fake::element(
                            "0/card/control",
                            Some("buttons-button-primary-default"),
                            "SIButton",
                            Some("Confirm"),
                            &["CloseToolOnConfirm", "Confirm"],
                        ),
                        fake::element(
                            "0/card/other",
                            Some("buttons-button-primary-default"),
                            "SIButton",
                            Some("Discard"),
                            &["Cancel"],
                        ),
                        fake::element(
                            "9/other",
                            Some("buttons-button-primary-default"),
                            "SIButton",
                            Some("Confirmar"),
                            &["CloseToolOnConfirm", "Confirm"],
                        ),
                        fake::element(
                            "0/card/ask",
                            Some("assistant"),
                            "SIButton",
                            Some("Ask assistant"),
                            &[CAN_ASK_ASSISTANT],
                        ),
                        fake::element("0/card/row", Some("PlayerRow"), "VisualElement", None, &[]),
                        fake::element(
                            "0/card/row/name",
                            Some(PLAYER_NAME),
                            "SIText",
                            Some("Diogo Costa"),
                            &[NAME_TEMPLATE],
                        ),
                        fake::element("0/card/row/pick", None, "SICheckBox", None, &[]),
                    ];
                    xs.last_mut().unwrap()["value"] = if mode == "unknown-state" {
                        Value::Null
                    } else {
                        json!(picked.to_string())
                    };
                    if mode == "duplicate" {
                        xs.push(fake::element(
                            "0/card/row/name2",
                            Some(PLAYER_NAME),
                            "SIText",
                            Some("Diogo Costa"),
                            &[NAME_TEMPLATE],
                        ));
                    }
                    if mode == "ambiguous confirm" {
                        xs.push(fake::element(
                            "0/card/confirm2",
                            Some("buttons-button-primary-default"),
                            "SIButton",
                            Some("Confirm"),
                            &["CloseToolOnConfirm", "Confirm"],
                        ));
                    }
                    if mode == "no assistant" {
                        xs.retain(|x| x["path"] != "0/card/ask");
                    }
                    fake::find(&xs, &q)
                }
                "ui_press" => {
                    let path = q["path"].as_str().unwrap();
                    presses.lock().unwrap().push(path.to_owned());
                    match path {
                        "0/card/ask" | "0/card/row/pick" => {
                            if mode != "assistant did nothing" {
                                picked = true
                            }
                        }
                        "0/card/control" => {
                            assert!(!sent);
                            sent = true
                        }
                        x => panic!("unrelated action: {x}"),
                    }
                    json!({})
                }
                x => panic!("unexpected club navigation or game write: {x}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        })
    }

    #[test]
    fn national_deadline_preview_and_submit_both_modes_against_the_same_stable_message() {
        for assistant in [true, false] {
            let hits = Arc::new(Mutex::new(vec![]));
            let server = server("ok", hits.clone());
            let _guard = BridgeEnv::set(server.addr());
            let mut args = if assistant {
                json!({"ask_assistant":true})
            } else {
                json!({"players":["Diogo Costa"]})
            };
            let preview = engine::execute("game_squad_register", &args).unwrap();
            assert_eq!(preview["dry_run"], true);
            assert_eq!(preview["planned_count"], 1);
            assert!(hits.lock().unwrap().is_empty());
            args["apply"] = json!(true);
            args["expect"] = json!(1);
            let out = engine::execute("game_squad_register", &args).unwrap();
            assert_eq!(out["sent"]["message_id"], "news:27");
            assert_eq!(out["sent"]["confirmed"], true);
            let expected = if assistant {
                "0/card/ask"
            } else {
                "0/card/row/pick"
            };
            assert_eq!(*hits.lock().unwrap(), [expected, "0/card/control"]);
        }
    }
    #[test]
    fn unrecognised_ambiguous_or_inert_selections_cannot_submit() {
        for (mode, assistant) in [
            ("unknown-state", false),
            ("duplicate", false),
            ("ambiguous confirm", false),
            ("no assistant", true),
            ("partial inbox", false),
            ("assistant did nothing", true),
        ] {
            let hits = Arc::new(Mutex::new(vec![]));
            let s = server(mode, hits.clone());
            let _guard = BridgeEnv::set(s.addr());
            let args = if assistant {
                json!({"ask_assistant":true,"apply":true})
            } else {
                json!({"players":["Diogo Costa"],"apply":true})
            };
            let err = engine::execute("game_squad_register", &args).unwrap_err();
            assert!(!err.message.contains("SquadScreen"), "{err}");
            let seen = hits.lock().unwrap();
            assert!(
                seen.iter()
                    .all(|h| mode == "assistant did nothing" && h == "0/card/ask"),
                "{mode}: {seen:?}"
            );
        }
    }
    #[test]
    fn panel_closure_wrong_id_or_unrelated_modal_neither_proves_submission_nor_triggers_retry() {
        for mode in ["unresolved", "lost ID", "unrelated modal"] {
            let hits = Arc::new(Mutex::new(vec![]));
            let s = server(mode, hits.clone());
            let _guard = BridgeEnv::set(s.addr());
            assert!(
                engine::execute(
                    "game_squad_register",
                    &json!({"players":["Diogo Costa"],"apply":true})
                )
                .is_err()
            );
            assert_eq!(*hits.lock().unwrap(), ["0/card/row/pick", "0/card/control"]);
        }
    }
}
