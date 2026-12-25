//! Saved Player database filter events (#164): save, load, reset or delete a named filter scope
//! through the game's native events. The caller must have `PlayerSearchReport` open.
use super::bridge;
use super::ui::{self, open_panels, pause};
use crate::reply::{Backend, Code, ToolError, ToolResult};
use serde_json::{Value, json};

const EVENT_SEARCH_SET_NAME: (u32, &str) = (844_385_618, "EventFmxSearchSetName");
const EVENT_STORE_FILTER: (u32, &str) = (1_261_923_380, "EventFmxFilterStoreFilter");
const EVENT_STORE_ATTRIBUTES: (u32, &str) = (1_162_503_525, "EventFmxFilterStoreAttributes");
const EVENT_STORE_CONDITIONS: (u32, &str) = (1_429_819_704, "EventFmxFilterStoreConditions");
const EVENT_RESTORE_FILTER: (u32, &str) = (1_278_564_656, "EventFmxFilterRestoreFilter");
const EVENT_RESTORE_ATTRIBUTES: (u32, &str) = (1_212_838_740, "EventFmxFilterRestoreAttributes");
const EVENT_RESTORE_CONDITIONS: (u32, &str) = (944_196_401, "EventFmxFilterRestoreConditions");
const EVENT_SEARCH_RESET: (u32, &str) = (1_634_760_547, "EventFmxSearchReset");
const EVENT_RESET_FILTER: (u32, &str) = (150, "EventFmxResetFilter");

fn scope_event(scope: &str, save: bool) -> Result<(u32, &'static str), ToolError> {
    let event = match (save, scope) {
        (true, "filter") => EVENT_STORE_FILTER,
        (true, "attributes") => EVENT_STORE_ATTRIBUTES,
        (true, "conditions") => EVENT_STORE_CONDITIONS,
        (false, "filter") => EVENT_RESTORE_FILTER,
        (false, "attributes") => EVENT_RESTORE_ATTRIBUTES,
        (false, "conditions") => EVENT_RESTORE_CONDITIONS,
        _ => {
            return Err(ToolError::invalid(
                format!("unknown scope {scope:?}"),
                "Pass scope as filter, attributes or conditions.",
            ));
        }
    };
    Ok(event)
}

fn clean_name(value: Option<&Value>, required: bool) -> Result<Option<String>, ToolError> {
    let name = match value {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_string())
        }
        Some(_) => {
            return Err(ToolError::invalid(
                "name must be a string",
                "Pass the saved search filter name.",
            ));
        }
    };
    if let Some(text) = &name
        && (text.chars().count() > 200 || text.chars().any(char::is_control))
    {
        return Err(ToolError::invalid(
            "name must be at most 200 characters without control characters",
            "Pass a plain saved search filter name.",
        ));
    }
    if required && name.is_none() {
        return Err(ToolError::invalid(
            "name is required for this action",
            "Pass the saved search filter name.",
        ));
    }
    Ok(name)
}

fn dispatch(event: (u32, &str), name: Option<&str>) -> Result<Value, ToolError> {
    let value = match name {
        Some(text) => json!({ "string": text }),
        None => Value::Null,
    };
    let sent = bridge::send_event_to_path(event.0, &["Human".to_string()], value)?;
    if sent["dispatched"].as_bool() != Some(true) {
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            format!("the game did not confirm {} dispatch", event.1),
            "Inspect the open Player database and retry; the event may or may not have been sent.",
        )
        .with_details(json!({ "dispatch": sent })));
    }
    Ok(sent)
}

/// The first bound player rows the report's table shows, in rendered order. This is the only
/// filter-state readback available without a value binding: the edit-search button label stays
/// `Edit Search` whether or not a saved filter is active.
fn table_signature(root: &str) -> Result<Value, ToolError> {
    let tables = ui::shown(json!({ "name": "playertable", "under": root, "limit": 8 }))?;
    let table = tables.first();
    if tables.len() > 1 {
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            "the Player database shows more than one player table",
            "Inspect the game screen and retry; the visible rows cannot be attributed to one table.",
        ));
    }
    let scope = table.map_or(root, |t| t.path.as_str());
    let names: Vec<String> = ui::shown(json!({ "type": "SIText", "under": scope, "limit": 200 }))?
        .into_iter()
        .filter(|el| {
            el.name.as_deref() == Some("primary-text") && el.under("player-name-button-template")
        })
        .filter_map(|el| ui::plain(&el))
        .collect();
    Ok(json!({
        "table_visible": table.is_some(),
        "rows_shown": names.len(),
        "first_rows": names.iter().take(5).cloned().collect::<Vec<_>>(),
    }))
}

fn read_report_state() -> Result<Value, ToolError> {
    let root = ui::find(json!({ "name": "PlayerSearchReport", "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .ok_or_else(|| {
            ToolError::new(
                Code::NotConfirmed,
                Backend::GameBridge,
                "PlayerSearchReport is no longer open after the filter event",
                "Inspect the game screen and retry; the event may or may not have been applied.",
            )
        })?;
    let label = ui::shown(json!({ "type": "SIText", "under": root.path, "limit": 200 }))?
        .into_iter()
        .find(|el| el.under("button-primary-label"))
        .and_then(|el| ui::plain(&el));
    let table = table_signature(&root.path)?;
    Ok(json!({
        "panel": "PlayerSearchReport",
        "edit_search_label": label,
        "table": table,
    }))
}

/// `game_player_search_filter`: save, load, reset or delete a saved Player database filter scope.
pub fn player_search_filter(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid("action is required", "Pass save, load, reset or delete.")
        })?;
    if !matches!(action, "save" | "load" | "reset" | "delete") {
        return Err(ToolError::invalid(
            format!("unknown action {action:?}"),
            "Pass action as save, load, reset or delete.",
        ));
    }
    let scope = arguments
        .get("scope")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("filter");
    if !matches!(scope, "filter" | "attributes" | "conditions") {
        return Err(ToolError::invalid(
            format!("unknown scope {scope:?}"),
            "Pass scope as filter, attributes or conditions.",
        ));
    }
    let required_name = matches!(action, "save" | "load");
    let name = clean_name(arguments.get("name"), required_name)?;
    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let plan: Vec<(u32, &'static str, Option<String>)> = match action {
        "save" => vec![
            (
                EVENT_SEARCH_SET_NAME.0,
                EVENT_SEARCH_SET_NAME.1,
                name.clone(),
            ),
            {
                let event = scope_event(scope, true)?;
                (event.0, event.1, name.clone())
            },
        ],
        "load" => {
            let event = scope_event(scope, false)?;
            vec![(event.0, event.1, name.clone())]
        }
        "reset" => vec![(EVENT_SEARCH_RESET.0, EVENT_SEARCH_RESET.1, name.clone())],
        "delete" => vec![(EVENT_RESET_FILTER.0, EVENT_RESET_FILTER.1, name.clone())],
        _ => unreachable!(),
    };
    if !apply {
        let events: Vec<Value> = plan
            .iter()
            .map(|(id, event_name, event_name_value)| {
                json!({
                    "event_id": id,
                    "event_name": event_name,
                    "name": event_name_value,
                })
            })
            .collect();
        return Ok(json!({
            "dry_run": true,
            "applied": false,
            "tool": "game_player_search_filter",
            "action": action,
            "scope": scope,
            "name": name,
            "events": events,
            "next_step": "Dry run: nothing was sent. Open the Player database first (game_player_search), then call again with apply: true to dispatch.",
        }));
    }
    let panels = open_panels()?;
    if !panels.iter().any(|panel| panel == "PlayerSearchReport") {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "PlayerSearchReport is not open",
            "Call game_player_search first to open the Player database, then retry.",
        ));
    }
    let before = read_report_state()?;
    let mut sent = Vec::with_capacity(plan.len());
    for (id, event_name, event_name_value) in &plan {
        let reply = dispatch((*id, event_name), event_name_value.as_deref())?;
        sent.push(json!({
            "event_id": id,
            "event_name": event_name,
            "name": event_name_value,
            "dispatch": reply,
        }));
    }
    pause();
    let after = read_report_state()?;
    let label_changed = before["edit_search_label"] != after["edit_search_label"];
    let table_changed = before["table"] != after["table"];
    let changed = label_changed || table_changed;
    let readback = json!({
        "panel": "PlayerSearchReport",
        "edit_search_label_before": before["edit_search_label"],
        "edit_search_label_after": after["edit_search_label"],
        "table_before": before["table"],
        "table_after": after["table"],
        "label_changed": label_changed,
        "table_changed": table_changed,
        "changed": changed,
    });
    let mut reply = json!({
        "applied": true,
        "dry_run": false,
        "tool": "game_player_search_filter",
        "action": action,
        "scope": scope,
        "name": name,
        "dispatched": true,
        "events": sent,
        "readback": readback,
        "verified": changed,
    });
    if !changed {
        reply["note"] = json!(
            "The game accepted the saved-filter event(s); neither the edit-search label nor the visible player rows changed, so the saved filter state is not independently confirmed. Saving stores the current filter without changing it; load and reset are the actions that change the rows."
        );
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{Arc, Mutex};

    #[test]
    fn preview_validates_actions_scopes_and_names_without_bridge() {
        for bad in [
            json!({}),
            json!({"action": "bogus"}),
            json!({"action": "save"}),
            json!({"action": "save", "name": "   "}),
            json!({"action": "save", "name": "x".repeat(201)}),
            json!({"action": "save", "name": "bad\nname"}),
            json!({"action": "load", "name": "A", "scope": "bogus"}),
        ] {
            let err = engine::execute("game_player_search_filter", &bad).unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument, "case: {bad}");
        }
        let preview = engine::execute(
            "game_player_search_filter",
            &json!({"action": "save", "scope": "attributes", "name": "My Filter"}),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_player_search_filter", &preview);
        assert_eq!(preview["dry_run"], true);
        assert_eq!(preview["events"].as_array().unwrap().len(), 2);
        assert_eq!(preview["events"][1]["event_id"], EVENT_STORE_ATTRIBUTES.0);
    }

    #[test]
    fn apply_refuses_when_player_database_is_closed_or_dispatch_is_unconfirmed() {
        {
            let srv = ScriptedServer::start(|line| {
                let q: Value = serde_json::from_str(line).unwrap();
                let result = match q["op"].as_str().unwrap() {
                    "game_state" => {
                        json!({"phase": "in_game", "is_live_match": false, "open_panels": []})
                    }
                    op => panic!("unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": result}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let err = engine::execute(
                "game_player_search_filter",
                &json!({"action": "load", "name": "A", "apply": true}),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::PreconditionFailed);
        }
        {
            let srv = ScriptedServer::start(|line| {
                let q: Value = serde_json::from_str(line).unwrap();
                let result = match q["op"].as_str().unwrap() {
                    "game_state" => {
                        json!({"phase": "in_game", "is_live_match": false, "open_panels": ["PlayerSearchReport"]})
                    }
                    "send_event" => json!({"dispatched": false, "reason": "refused"}),
                    "ui_find" => json!({"matches": [
                        {"path": "0/1", "shown": true, "type": "Panel", "name": "PlayerSearchReport", "ancestors": []},
                        {"path": "0/1/2", "shown": true, "type": "SIText", "name": "label", "text": "Edit Search", "ancestors": ["button-primary-label"]}
                    ]}),
                    op => panic!("unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": result}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let err = engine::execute(
                "game_player_search_filter",
                &json!({"action": "reset", "apply": true}),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::NotConfirmed);
        }
    }

    #[test]
    fn load_reset_and_delete_dispatch_expected_events() {
        for (args, expected) in [
            (
                json!({"action": "load", "scope": "conditions", "name": "A"}),
                EVENT_RESTORE_CONDITIONS.0,
            ),
            (json!({"action": "reset"}), EVENT_SEARCH_RESET.0),
            (
                json!({"action": "delete", "name": "A"}),
                EVENT_RESET_FILTER.0,
            ),
        ] {
            let srv = ScriptedServer::start(move |line| {
                let q: Value = serde_json::from_str(line).unwrap();
                let result = match q["op"].as_str().unwrap() {
                    "game_state" => {
                        json!({"phase": "in_game", "is_live_match": false, "open_panels": ["PlayerSearchReport"]})
                    }
                    "send_event" => {
                        assert_eq!(q["event_id"], json!(expected));
                        json!({"dispatched": true, "event_id": q["event_id"], "target": {"type": "Human", "candidates": 1}})
                    }
                    "ui_find" => json!({"matches": []}),
                    op => panic!("unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": result}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let mut with_apply = args.clone();
            with_apply["apply"] = json!(true);
            let err = engine::execute("game_player_search_filter", &with_apply).unwrap_err();
            // ui_find returns no report root: readback fails closed after dispatch.
            assert_eq!(err.code, Code::NotConfirmed, "case: {args}");
        }
    }

    #[test]
    fn table_readback_reports_unchanged_and_changed_rows() {
        use std::sync::atomic::{AtomicBool, Ordering};
        for changed in [false, true] {
            let flip = Arc::new(AtomicBool::new(false));
            let state = flip.clone();
            let srv = ScriptedServer::start(move |line| {
                let q: Value = serde_json::from_str(line).unwrap();
                let result = match q["op"].as_str().unwrap() {
                    "game_state" => {
                        json!({"phase": "in_game", "is_live_match": false, "open_panels": ["PlayerSearchReport"]})
                    }
                    "send_event" => {
                        if changed {
                            state.store(true, Ordering::SeqCst);
                        }
                        json!({"dispatched": true, "event_id": q["event_id"], "target": {"type": "Human", "candidates": 1}})
                    }
                    "ui_find" if q["name"] == json!("playertable") => json!({"matches": [
                        {"path": "0/1/9", "shown": true, "type": "Panel", "name": "playertable", "ancestors": []}
                    ]}),
                    "ui_find" if q["type"] == json!("SIText") => {
                        let rows: Vec<Value> = if state.load(Ordering::SeqCst) {
                            vec!["Hugo Lloris"]
                        } else {
                            vec!["Robert Lewandowski"]
                        }
                        .into_iter()
                        .enumerate()
                        .map(|(i, name)| {
                            json!({
                                "path": format!("0/1/9/{i}"),
                                "shown": true,
                                "type": "SIText",
                                "name": "primary-text",
                                "text": name,
                                "ancestors": ["player-name-button-template"]
                            })
                        })
                        .chain([json!({
                            "path": "0/1/2",
                            "shown": true,
                            "type": "SIText",
                            "name": "label",
                            "text": "Edit Search",
                            "ancestors": ["button-primary-label"]
                        })])
                        .collect();
                        json!({"matches": rows})
                    }
                    "ui_find" => json!({"matches": [
                        {"path": "0/1", "shown": true, "type": "Panel", "name": "PlayerSearchReport", "ancestors": []}
                    ]}),
                    op => panic!("unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": result}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let out = engine::execute(
                "game_player_search_filter",
                &json!({"action": "load", "scope": "filter", "name": "Targets", "apply": true}),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_player_search_filter", &out);
            assert_eq!(out["readback"]["table_changed"], json!(changed));
            assert_eq!(out["readback"]["label_changed"], json!(false));
            assert_eq!(out["verified"], json!(changed));
            assert_eq!(
                out["readback"]["table_before"]["first_rows"],
                json!(["Robert Lewandowski"])
            );
            assert_eq!(
                out["readback"]["table_after"]["first_rows"],
                json!([if changed {
                    "Hugo Lloris"
                } else {
                    "Robert Lewandowski"
                }])
            );
            if !changed {
                assert!(out["note"].as_str().is_some());
            }
        }
    }

    #[test]
    fn apply_dispatches_expected_events_and_values_after_opening_player_search() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let log = sent.clone();
        let srv = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => {
                    json!({"phase": "in_game", "is_live_match": false, "open_panels": ["PlayerSearchReport"]})
                }
                "send_event" => {
                    log.lock().unwrap().push(q.clone());
                    json!({"dispatched": true, "event_id": q["event_id"], "target": {"type": "Human", "candidates": 1}})
                }
                "ui_find" if q["name"] == json!("playertable") => json!({"matches": []}),
                "ui_find" => json!({"matches": [
                    {"path": "0/1", "shown": true, "type": "Panel", "name": "PlayerSearchReport", "ancestors": []},
                    {"path": "0/1/2", "shown": true, "type": "SIText", "name": "label", "text": "Edit Search", "ancestors": ["button-primary-label"]}
                ]}),
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        let out = engine::execute(
            "game_player_search_filter",
            &json!({"action": "save", "scope": "filter", "name": "Targets", "apply": true}),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_player_search_filter", &out);
        assert_eq!(out["dispatched"], true);
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0]["event_id"], EVENT_SEARCH_SET_NAME.0);
        assert_eq!(sent[0]["target"]["path"], json!(["Human"]));
        assert_eq!(sent[0]["value"]["string"], "Targets");
        assert_eq!(sent[1]["event_id"], EVENT_STORE_FILTER.0);
        assert_eq!(sent[1]["value"]["string"], "Targets");
    }
}
