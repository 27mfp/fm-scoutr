//! #277: the national deadline is a tool over PortalScreen, not a club registration card.
//! Only use controls owned by the active national tool. Unknown layouts stay read-only.
use super::{INTERNATIONAL, NAME_TEMPLATE, PLAYER_NAME, REGISTRATION};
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
    let name = if assistant {
        "buttons-button-secondary-default"
    } else {
        "buttons-button-primary-default"
    };
    let q = json!({"type":"SIButton","name":name,"under":root.path});
    Ok(visible(q)?
        .into_iter()
        .filter(|b| {
            root.contains(b)
                && if assistant {
                    // #283: the national footer has three secondary buttons (Pick, Clear
                    // and Undo). AutoSelect inside AssistantEnabled identifies only Pick;
                    // its translated label lives on a child SIText, not on this button.
                    b.ancestors
                        .windows(2)
                        .any(|a| a[0] == "AutoSelect" && a[1] == "AssistantEnabled")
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
            "AutoSelect button inside AssistantEnabled on the national registration footer"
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
            .and_then(|s| {
                s.strip_suffix(" a ser decidida")
                    .or_else(|| s.strip_suffix(" por decidir"))
            })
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

// Use a single state snapshot: a stale CanContinue (seen before we sent anything),
// a closed card alone, or a switch to a different screen is not a submission receipt.
fn has_panel(state: &Value, name: &str) -> bool {
    state["open_panels"]
        .as_array()
        .is_some_and(|xs| xs.iter().any(|p| p == name))
}
fn same_portal(state: &Value) -> bool {
    state["phase"] == "in_game"
        && state["is_processing"] != true
        && state["is_live_match"] != true
        && has_panel(state, "PortalScreen")
        && !has_panel(state, REGISTRATION)
}
fn deadline_portal(state: &Value) -> bool {
    same_portal(state) && !has_panel(state, crate::game::club::MODAL_DIALOG)
}
fn need_action_here(state: &Value) -> bool {
    deadline_portal(state) && has_panel(state, INTERNATIONAL) && state["flow_state"] == "NeedAction"
}
// Only the extra modal produced by an explicitly dispatched national footer Confirm
// can be acknowledged. Scope all labels and the enabled action to that one dialog.
fn submit_modal_button() -> R<ui::Element> {
    let modal = crate::game::club::MODAL_DIALOG;
    let state = bridge::game_state()?;
    if !same_portal(&state) || !has_panel(&state, modal) {
        return Err(unavailable(
            "national submission confirmation is not on the same portal",
        ));
    }
    let root = unique(visible(json!({"name":modal}))?, "national submission modal")?;
    let field = |key| -> R<String> {
        let item = unique(
            visible(json!({"under":root.path,"name":key,"type":"SIText"}))?,
            key,
        )?;
        ui::plain(&item)
            .filter(|_| root.contains(&item))
            .ok_or_else(|| unavailable("confirmation text is missing"))
    };
    let title = labels::norm(&field("dialog-title")?);
    let desc = labels::norm(&field("dialog-description")?);
    let (confirm, cancel) = match (title.as_str(), desc.as_str()) {
        ("please confirm", "submit completed squad list?") => ("confirm", None),
        ("confirmar" | "por favor, confirme", "enviar lista completa do plantel?") => {
            ("confirmar", None)
        }
        // #306 captured the unpunctuated title AND both action captions. Require
        // their separate button roles: a Confirmar elsewhere is not permission.
        ("por favor confirme", "enviar lista completa do plantel?") => {
            ("confirmar", Some("cancelar"))
        }
        _ => {
            return Err(unavailable(
                "unexpected national submission dialog; left untouched",
            ));
        }
    };
    let choice = |name, slot, expected| -> R<ui::Element> {
        let button = unique(
            visible(json!({"under":root.path,"name":name,"type":"SIButton"}))?
                .into_iter()
                .filter(|b| {
                    b.enabled
                        && b.under(slot)
                        && b.under("notifications-modal-dialog-actions-default")
                        && root.contains(b)
                })
                .collect(),
            "enabled submission button inside the dialog actions",
        )?;
        let caption = unique(
            texts(&button)?
                .into_iter()
                .filter(|t| button.contains(t))
                .filter_map(|t| ui::plain(&t))
                .collect(),
            "submission button caption",
        )?;
        if labels::norm(&caption) != expected {
            return Err(unavailable(
                "unexpected button caption on national submission dialog",
            ));
        }
        Ok(button)
    };
    if let Some(cancel) = cancel {
        choice(
            "buttons-button-secondary-default",
            "si-visible-secondary",
            cancel,
        )?;
    }
    choice(
        "buttons-button-primary-default",
        "si-visible-primary",
        confirm,
    )
}
fn receipt(needed: bool, pinned: Option<&(String, String)>, footer_sent: bool) -> R<Value> {
    let mut modal_acknowledged = false;
    verified("international squad submission", || {
        let state = bridge::game_state()?;
        if has_panel(&state, crate::game::club::MODAL_DIALOG) {
            if !footer_sent {
                return Err(unavailable(
                    "unexpected confirmation dialog; left untouched",
                ));
            }
            if !modal_acknowledged {
                checked_click(submit_modal_button)?;
                modal_acknowledged = true;
            }
            // The click alone is not a receipt. A lingering or replacement modal must
            // never receive a second press; keep waiting for the original read-back.
            return Ok(None);
        }
        if !deadline_portal(&state) || has_panel(&state, INTERNATIONAL) {
            return Ok(None);
        }
        if needed && state["flow_state"] == "CanContinue" {
            return Ok(Some(
                json!({"confirmed":true,"evidence":"deadline_flow_transition",
                "from":"NeedAction","to":"CanContinue"}),
            ));
        }
        if let Some((id, title)) = pinned
            && responded(id, title)?
        {
            return Ok(Some(json!({"confirmed":true,"evidence":"inbox_response",
                "message_id":id,"title":title,"responded":true})));
        }
        Ok(None)
    })
}

// The assistant chooses the squad; this is a panel action, not a mutation of virtualised
// player rows. In particular, no part of this path (including read-back) calls choices().
fn assistant_run(args: &Value, apply: bool) -> ToolResult {
    let root = screen()?;
    stable_button(true)?;
    let confirm = button(&root, false)?;
    if !apply {
        return Ok(
            json!({"panel":INTERNATIONAL,"dry_run":true,"applied":false,"planned_count":1,
            "asked_assistant":"planned","players":[],"confirm_available":confirm.enabled,"sent":null,
            "scope":"assistant selection on the open national deadline"}),
        );
    }
    crate::write_guard::check_expect(args, 1, "national squad registration changes")?;
    let needed = need_action_here(&bridge::game_state()?);
    // The flow transition does not require an inbox row. Without an initial NeedAction,
    // retain the stronger, preexisting same-message check rather than accepting CanContinue.
    let pinned = if needed {
        pending_deadline().ok()
    } else {
        Some(pending_deadline()?)
    };
    let expected_control = |ask| {
        let current = screen()?;
        if root != current {
            return Err(unavailable(
                "national registration panel changed before dispatch",
            ));
        }
        stable_button(ask)
    };
    checked_click(|| {
        if needed && !need_action_here(&bridge::game_state()?) {
            return Err(unavailable(
                "deadline is no longer awaiting selection; no assistant command sent",
            ));
        }
        expected_control(true)
    })?;
    let still_open = ui::wait_for(
        INTERNATIONAL,
        "enabled national confirm or assistant closing the deadline",
        || {
            let state = bridge::game_state()?;
            if state["is_processing"] == true {
                return Ok(None);
            }
            if !deadline_portal(&state) {
                return Err(unavailable(
                    "context changed after asking the assistant; not confirming another screen",
                ));
            }
            if !has_panel(&state, INTERNATIONAL) {
                return Ok(Some(false));
            }
            let current = screen()?;
            if current != root {
                return Err(unavailable(
                    "national registration panel was replaced after asking assistant",
                ));
            }
            Ok(button(&current, false)?.enabled.then_some(true))
        },
    );
    // The national tool can close asynchronously after the single assistant press, between
    // two guard reads or before the explicit confirm is delivered. Never retry the click:
    // only a contextual receipt can turn such a race into success.
    let confirm_result = still_open.and_then(|open| {
        if open {
            checked_click(|| expected_control(false)).map(|()| true)
        } else {
            Ok(false)
        }
    });
    let footer_sent = match confirm_result {
        Ok(sent) => sent,
        Err(error) if has_panel(&bridge::game_state()?, INTERNATIONAL) => return Err(error),
        Err(_) => false, // no positive footer dispatch; never answer a new modal.
    };
    let sent = receipt(needed, pinned.as_ref(), footer_sent)?;
    Ok(
        json!({"panel":INTERNATIONAL,"applied":true,"planned_count":1,"asked_assistant":true,
        "players":[],"sent":sent}),
    )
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
    if assistant {
        return assistant_run(args, apply);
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
    if !apply {
        return Ok(
            json!({"panel":INTERNATIONAL,"dry_run":true,"applied":false,"planned_count":changes,
            "asked_assistant":null,"players":planned,"confirm_available":submit.enabled,"sent":null,
            "scope":"currently rendered selection","next_step":"Review the list and quotas in FM. Apply with the preview's expected count to submit the national squad."}),
        );
    }
    crate::write_guard::check_expect(args, changes, "national squad registration changes")?;
    let (id, title) = pending_deadline()?;
    let needed = need_action_here(&bridge::game_state()?);
    {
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
    let sent = receipt(needed, Some(&(id, title)), false)?;
    Ok(
        json!({"panel":INTERNATIONAL,"applied":true,"planned_count":changes,
        "asked_assistant":false,"players":planned,"sent":sent}),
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

    // Footer names/ancestry follow the EN live tree in #283. PT is a synthetic
    // translation fixture; row widgets model the selection contract, not a live save.
    fn server(mode: &'static str, presses: Arc<Mutex<Vec<String>>>) -> ScriptedServer {
        let mut picked = false;
        let mut sent = false;
        let mut acknowledged = false;
        ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec!["PortalScreen", "OverviewTitleBar"];
                    if !sent {
                        panels.push(INTERNATIONAL)
                    }
                    if sent
                        && (mode == "unrelated modal"
                            || mode == "EN flow modal"
                            || (mode.contains("final dialog")
                                && (!acknowledged || mode.ends_with("lingers"))))
                    {
                        panels.push(crate::game::club::MODAL_DIALOG)
                    }
                    if sent && mode == "EN flow other screen" {
                        panels.retain(|p| *p != "PortalScreen");
                        panels.push("UnrelatedScreen");
                    }
                    let completed = mode.starts_with("EN flow") || mode.starts_with("PT flow");
                    let flow = if matches!(mode, "already continue" | "PT deadline title")
                        || (sent && completed)
                    {
                        "CanContinue"
                    } else {
                        "NeedAction"
                    };
                    json!({"phase":"in_game","flow_state":flow,"open_panels":panels,"is_live_match":false})
                }
                "inbox_list" => {
                    let title = if mode == "PT deadline title" {
                        "Convocatória de Portugal a ser decidida"
                    } else {
                        "Portugal squad to be decided"
                    };
                    let items = if mode.starts_with("EN flow")
                        || mode.starts_with("PT flow")
                        || mode == "already continue"
                    {
                        // Real resolved messages may disappear immediately; no invented responded:true.
                        vec![]
                    } else if sent && mode == "lost ID" {
                        vec![
                            json!({"id":"news:other","title":"Portugal squad to be decided","responded":true}),
                        ]
                    } else {
                        vec![
                            json!({"id":"news:27","index":if sent{4}else{0},"title":title,"responded":sent && mode!="unresolved"}),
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
                            None,
                            &["CloseToolOnConfirm", "Confirm", "Frame"],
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
                            Some("buttons-button-secondary-default"),
                            "SIButton",
                            None,
                            &["AutoSelect", "AssistantEnabled", "Frame"],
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
                    let (ask_label, confirm_label) = if mode.starts_with("PT ") {
                        ("Pedir ao adjunto", "Confirmar")
                    } else {
                        ("Ask Assistant to Pick", "Confirm")
                    };
                    xs.extend([
                        fake::element(
                            "0/card/ask/text",
                            None,
                            "SIText",
                            Some(ask_label),
                            &["AutoSelect", "AssistantEnabled", "Frame"],
                        ),
                        fake::element(
                            "0/card/control/text",
                            None,
                            "SIText",
                            Some(confirm_label),
                            &["CloseToolOnConfirm", "Confirm", "Frame"],
                        ),
                        fake::element(
                            "0/card/clear",
                            Some("buttons-button-secondary-default"),
                            "SIButton",
                            None,
                            &["Clear", "clear-all-enabled", "Frame"],
                        ),
                        fake::element(
                            "0/card/undo",
                            Some("buttons-button-secondary-default"),
                            "SIButton",
                            None,
                            &["buttons-button-secondary-default", "undo-enabled", "Frame"],
                        ),
                        fake::element(
                            "9/footer/ask",
                            Some("buttons-button-secondary-default"),
                            "SIButton",
                            None,
                            &["AutoSelect", "AssistantEnabled", "Frame"],
                        ),
                    ]);
                    if mode.contains("final dialog") {
                        let pt = mode.starts_with("PT flow");
                        let mut description = if pt {
                            "Enviar lista completa do plantel?"
                        } else {
                            "Submit completed squad list?"
                        };
                        if mode.ends_with("other action") {
                            description = "Discard squad list?";
                        }
                        let primary = if mode.ends_with("wrong label") {
                            "Cancel"
                        } else if pt {
                            "Confirmar"
                        } else {
                            "Confirm"
                        };
                        xs.extend([
                            fake::element(
                                "0/modal",
                                Some(crate::game::club::MODAL_DIALOG),
                                "VisualElement",
                                None,
                                &[],
                            ),
                            fake::element(
                                "0/modal/title",
                                Some("dialog-title"),
                                "SIText",
                                Some(if mode.contains("captured PT") {
                                    "Por Favor Confirme"
                                } else if pt {
                                    "Confirmar"
                                } else {
                                    "Please Confirm"
                                }),
                                &[],
                            ),
                            fake::element(
                                "0/modal/desc",
                                Some("dialog-description"),
                                "SIText",
                                Some(description),
                                &[],
                            ),
                            fake::element(
                                "0/modal/yes",
                                Some("buttons-button-primary-default"),
                                "SIButton",
                                None,
                                &[
                                    "si-visible-primary",
                                    "notifications-modal-dialog-actions-default",
                                    "GenericModalDialog",
                                ],
                            ),
                            fake::element(
                                "0/modal/yes/label",
                                Some("text"),
                                "SIText",
                                Some(primary),
                                &[],
                            ),
                            fake::element(
                                "0/modal/no",
                                Some("buttons-button-secondary-default"),
                                "SIButton",
                                None,
                                &[
                                    "si-visible-secondary",
                                    "notifications-modal-dialog-actions-default",
                                ],
                            ),
                        ]);
                        xs.push(fake::element(
                            "0/modal/no/text",
                            Some("text"),
                            "SIText",
                            Some(if mode.ends_with("wrong cancel") {
                                "Sair"
                            } else if pt {
                                "Cancelar"
                            } else {
                                "Cancel"
                            }),
                            &[],
                        ));
                        if mode.ends_with("ambiguous") {
                            xs.push(fake::element(
                                "0/modal2",
                                Some(crate::game::club::MODAL_DIALOG),
                                "VisualElement",
                                None,
                                &[],
                            ));
                        }
                    }
                    if mode == "duplicate assistant" {
                        let mut twin = xs[4].clone();
                        twin["path"] = json!("0/card/second-ask");
                        xs.push(twin);
                    }
                    if mode == "wrong assistant container" {
                        xs[4]["ancestors"] = json!(["AutoSelect", "Frame"]);
                    }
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
                    if mode.starts_with("EN flow")
                        || mode.starts_with("PT flow")
                        || mode == "already continue"
                    {
                        // A name is rendered but doesn't have an individually identifiable row,
                        // as in #283. An assistant request must never inspect a player widget.
                        assert_ne!(q["name"], PLAYER_NAME);
                        assert_ne!(q["type"], "SICheckBox");
                    }
                    if mode == "disabled confirm" {
                        xs[1]["enabled"] = json!(false);
                    }
                    fake::find(&xs, &q)
                }
                "ui_press" => {
                    let path = q["path"].as_str().unwrap();
                    presses.lock().unwrap().push(path.to_owned());
                    match path {
                        "0/card/ask" | "0/card/row/pick" => {
                            picked = true;
                            if mode == "PT flow auto-close" && path == "0/card/ask" {
                                sent = true;
                            }
                        }
                        "0/card/control" => {
                            assert!(!sent);
                            sent = true
                        }
                        "0/modal/yes" => {
                            assert!(sent && !acknowledged);
                            acknowledged = true;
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
    fn portuguese_registration_pins_the_actual_deadline_even_without_a_flow_transition() {
        for title in [
            "Portugal squad to be decided",
            "Convocatória de Portugal por decidir",
            "Convocatória de Cabo Verde a ser decidida",
        ] {
            assert!(deadline_title(title), "{title}");
        }
        for title in [
            "Convocatória de a ser decidida",
            "Re: Convocatória de Portugal a ser decidida",
            "Convocatória de Portugal a ser decidida amanhã",
        ] {
            assert!(!deadline_title(title), "{title}");
        }
        let hits = Arc::new(Mutex::new(vec![]));
        let server = server("PT deadline title", hits.clone());
        let _env = BridgeEnv::set(server.addr());
        let result = engine::execute(
            "game_squad_register",
            &json!({"ask_assistant":true,"apply":true}),
        )
        .unwrap();
        assert_eq!(result["sent"]["evidence"], "inbox_response");
        assert_eq!(result["sent"]["message_id"], "news:27");
        assert_eq!(
            result["sent"]["title"],
            "Convocatória de Portugal a ser decidida"
        );
        assert_eq!(*hits.lock().unwrap(), ["0/card/ask", "0/card/control"]);
    }
    #[test]
    fn unrecognised_ambiguous_or_inert_selections_cannot_submit() {
        for (mode, assistant) in [
            ("unknown-state", false),
            ("duplicate", false),
            ("ambiguous confirm", false),
            ("no assistant", true),
            ("duplicate assistant", true),
            ("wrong assistant container", true),
            ("partial inbox", false),
            ("disabled confirm", true),
            ("already continue", true),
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
                    .all(|h| mode == "disabled confirm" && h == "0/card/ask"),
                "{mode}: {seen:?}"
            );
        }
    }
    #[test]
    fn assistant_does_not_bind_player_rows_and_verifies_only_a_new_deadline_transition() {
        for mode in ["EN flow", "PT flow", "PT flow auto-close"] {
            let hits = Arc::new(Mutex::new(vec![]));
            let s = server(mode, hits.clone());
            let _guard = BridgeEnv::set(s.addr());
            let preview =
                engine::execute("game_squad_register", &json!({"ask_assistant":true})).unwrap();
            assert_eq!(preview["dry_run"], true);
            assert!(hits.lock().unwrap().is_empty());
            let out = engine::execute(
                "game_squad_register",
                &json!({"ask_assistant":true,"apply":true,"expect":1}),
            )
            .unwrap();
            assert_eq!(out["sent"]["evidence"], "deadline_flow_transition");
            assert_eq!(out["sent"]["to"], "CanContinue");
            assert!(out["sent"].get("responded").is_none());
            let expected = if mode.ends_with("auto-close") {
                vec!["0/card/ask"]
            } else {
                vec!["0/card/ask", "0/card/control"]
            };
            assert_eq!(*hits.lock().unwrap(), expected);
        }
    }
    #[test]
    fn only_a_proven_final_squad_modal_after_the_footer_is_acknowledged_once() {
        for (mode, positive, presses) in [
            ("EN flow final dialog", true, 3),
            ("PT flow final dialog", true, 3),
            ("PT flow final dialog captured PT", true, 3),
            ("PT flow final dialog captured PT other action", false, 2),
            ("PT flow final dialog captured PT wrong label", false, 2),
            ("PT flow final dialog captured PT wrong cancel", false, 2),
            ("PT flow final dialog captured PT lingers", false, 3),
            ("EN flow final dialog other action", false, 2),
            ("EN flow final dialog wrong label", false, 2),
            ("EN flow final dialog ambiguous", false, 2),
            ("EN flow final dialog lingers", false, 3),
        ] {
            let hits = Arc::new(Mutex::new(vec![]));
            let s = server(mode, hits.clone());
            let _guard = BridgeEnv::set(s.addr());
            let args = |apply| json!({"ask_assistant":true,"apply":apply});
            assert_eq!(
                engine::execute("game_squad_register", &args(false)).unwrap()["dry_run"],
                true
            );
            assert!(hits.lock().unwrap().is_empty());
            let out = engine::execute("game_squad_register", &args(true));
            if positive {
                assert_eq!(out.unwrap()["sent"]["confirmed"], true);
            } else {
                assert!(out.is_err(), "{mode}");
            }
            assert_eq!(
                &*hits.lock().unwrap(),
                &["0/card/ask", "0/card/control", "0/modal/yes"][..presses],
                "{mode}"
            );
        }
    }
    #[test]
    fn can_continue_on_another_screen_or_behind_a_modal_is_not_an_assistant_receipt() {
        for mode in ["EN flow modal", "EN flow other screen"] {
            let hits = Arc::new(Mutex::new(vec![]));
            let s = server(mode, hits.clone());
            let _guard = BridgeEnv::set(s.addr());
            assert!(
                engine::execute(
                    "game_squad_register",
                    &json!({"ask_assistant":true,"apply":true})
                )
                .is_err()
            );
            assert_eq!(*hits.lock().unwrap(), ["0/card/ask", "0/card/control"]);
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
