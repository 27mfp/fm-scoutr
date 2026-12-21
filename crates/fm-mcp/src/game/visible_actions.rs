//! Resolve the visible panel, target and bound operation before the one dispatch.
use super::{bridge, ui};
use crate::reply::{Backend, Code, ToolError};
use serde_json::{Value, json};
pub(super) type R<T> = Result<T, ToolError>;
pub(super) fn unavailable(why: impl Into<String>) -> ToolError {
    ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        why,
        "Open the requested screen with the target and action visible. Inspect it with game_ui_find before retrying.",
    )
}
pub(super) fn required<'a>(v: &'a Value, key: &str) -> R<&'a str> {
    v[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 200 && !s.chars().any(char::is_control))
        .ok_or_else(|| {
            ToolError::invalid(
                format!("missing or invalid {key}"),
                "Pass an exact nonempty value as shown by the game.",
            )
        })
}
pub(super) fn unique<T>(mut xs: Vec<T>, what: &str) -> R<T> {
    if xs.len() != 1 {
        return Err(unavailable(format!(
            "expected one visible {what}; found {}",
            xs.len()
        )));
    }
    Ok(xs.pop().unwrap())
}
pub(super) fn visible(q: Value) -> R<Vec<ui::Element>> {
    let mut q = q
        .as_object()
        .cloned()
        .ok_or_else(|| unavailable("invalid UI query"))?;
    q.insert("limit".into(), json!(ui::FIND_LIMIT));
    let raw = bridge::ui_find(q)?;
    if raw["complete"].as_bool() != Some(true) {
        return Err(unavailable(
            "UI traversal incomplete; refusing ambiguous or truncated data",
        ));
    }
    let matches = raw["matches"]
        .as_array()
        .ok_or_else(|| unavailable("UI traversal returned no matches field"))?;
    Ok(matches
        .iter()
        .map(ui::Element::parse)
        .filter(|e| e.shown && !e.path.is_empty())
        .collect())
}
/// Accept a panel containing its named content table, but never choose between sibling panels.
pub(super) fn maybe_panel(ids: &[&str]) -> R<Option<ui::Element>> {
    let mut xs = vec![];
    for id in ids {
        xs.extend(visible(json!({"name":id}))?)
    }
    xs.sort_by_key(|n| n.path.len());
    let Some(deepest) = xs.pop() else {
        return Ok(None);
    };
    if xs.iter().all(|ancestor| ancestor.contains(&deepest)) {
        Ok(Some(deepest))
    } else {
        Err(unavailable(format!(
            "ambiguous visible {}",
            ids.join(" / ")
        )))
    }
}
pub(super) fn panel(ids: &[&str]) -> R<ui::Element> {
    maybe_panel(ids)?.ok_or_else(|| unavailable(format!("no visible {}", ids.join(" / "))))
}
pub(super) fn wait_panel(ids: &[&str]) -> R<ui::Element> {
    verified("expected panel", || maybe_panel(ids))
}
pub(super) fn named(root: &ui::Element, ids: &[&str]) -> R<Vec<ui::Element>> {
    let mut xs = vec![];
    for id in ids {
        xs.extend(
            visible(json!({"under":root.path,"name":id}))?
                .into_iter()
                .filter(|e| root.contains(e)),
        )
    }
    Ok(xs)
}
pub(super) fn texts(root: &ui::Element) -> R<Vec<ui::Element>> {
    visible(json!({"under":root.path,"type":"SIText"}))
}
pub(super) fn matches_event(item: &Value, events: &[&str]) -> bool {
    item["events"].as_array().is_some_and(|es| {
        es.iter().any(|e| {
            e["event_name"]
                .as_str()
                .is_some_and(|v| events.contains(&v))
                || e["event_id"].as_u64().is_some_and(|id| {
                    events.iter().any(|s| {
                        s.strip_prefix('#').and_then(|v| v.parse::<u64>().ok()) == Some(id)
                    })
                })
        })
    })
}
pub(super) fn controls(root: &ui::Element, events: &[&str], ids: &[&str]) -> R<Vec<ui::Element>> {
    let buttons = visible(json!({"under":root.path,"type":"SIButton"}))?;
    let mut found = vec![];
    for chunk in buttons.chunks(64) {
        let paths: Vec<_> = chunk.iter().map(|n| n.path.clone()).collect();
        let bindings = bridge::ui_bindings(&paths, false)?;
        for n in chunk.iter().filter(|n| n.enabled) {
            let item = bindings
                .as_ref()
                .and_then(|b| b["items"].as_array())
                .and_then(|items| items.iter().find(|it| it["path"] == n.path));
            let identified = item.is_some_and(|it| matches_event(it, events));
            let conflicting = item
                .and_then(|it| it["events"].as_array())
                .is_some_and(|xs| {
                    xs.iter()
                        .any(|e| e["event_name"].is_string() || e["event_id"].is_number())
                });
            if identified || (!conflicting && n.name.as_deref().is_some_and(|id| ids.contains(&id)))
            {
                found.push(n.clone());
            }
        }
    }
    Ok(found)
}
pub(super) fn click(n: &ui::Element) -> R<()> {
    if !n.shown || !n.enabled {
        return Err(unavailable("action hidden or disabled"));
    }
    bridge::ui_press(&n.path, n.name.as_deref().or(n.text.as_deref()), false).map(|_| ())
}
pub(super) fn verified<T>(step: &str, check: impl FnMut() -> R<Option<T>>) -> R<T> {
    ui::poll_for(ui::READ_BACK_TRIES, check)
        .map_err(|e| {
            ui::not_confirmed(
                step,
                format!(
                    "dispatch sent once; read-back unavailable: {}. Inspect before retrying.",
                    e.message
                ),
            )
        })?
        .ok_or_else(|| {
            ui::not_confirmed(
                step,
                "action sent once; expected state not seen. Do not repeat until checked.",
            )
        })
}
fn is_item(n: &ui::Element) -> bool {
    n.classes.iter().any(|s| {
        matches!(
            s.as_str(),
            "unity-collection-view__item" | "unity-list-view__item" | "si-table-row"
        )
    }) || n
        .name
        .as_deref()
        .is_some_and(|s| s.ends_with("Row") || matches!(s, "row" | "data-row" | "table-row"))
}
pub(super) fn row_for(root: &ui::Element, cell: &ui::Element) -> R<ui::Element> {
    let mut p = cell.path.as_str();
    while let Some((up, _)) = p.rsplit_once('/') {
        if up == root.path || !up.starts_with(&format!("{}/", root.path)) {
            break;
        }
        let n = ui::find(json!({"under":up,"limit":1}))?
            .into_iter()
            .next()
            .filter(|n| n.path == up && n.shown);
        if let Some(n) = n.filter(is_item) {
            return Ok(n);
        }
        p = up;
    }
    Err(unavailable(
        "target not bound to an identifiable visible row",
    ))
}
pub(super) fn target(root: &ui::Element, label: &str) -> R<ui::Element> {
    let exact = visible(json!({"under":root.path,"text":label,"type":"SIText"}))?
        .into_iter()
        .filter(|n| {
            ui::plain(n).as_deref() == Some(label)
                && !n.under("column-headers")
                && !n.under("NationLink")
        })
        .collect();
    row_for(root, &unique(exact, "exact target label")?)
}
pub(super) fn checked_click(find: impl Fn() -> R<ui::Element>) -> R<()> {
    let a = find()?;
    let b = find()?;
    if a != b {
        return Err(unavailable("target moved before dispatch"));
    }
    click(&b)
}
pub(super) fn button(root: &ui::Element, ev: &[&str], ids: &[&str]) -> R<ui::Element> {
    unique(controls(root, ev, ids)?, "enabled action for the target")
}
pub(super) fn fill(root: &ui::Element, new_name: &str, events: &[&str], ids: &[&str]) -> R<()> {
    let get = || {
        unique(
            visible(json!({"under":root.path,"type":"TextField"}))?,
            "name field",
        )
    };
    let input = get()?;
    if !input.enabled {
        return Err(unavailable("name field disabled"));
    }
    bridge::ui_set_value(&input.path, json!(new_name))?;
    let bound = get()?;
    if bound.path != input.path || bound.value.as_deref() != Some(new_name) {
        return Err(unavailable("name field not verified; nothing confirmed"));
    }
    checked_click(|| button(root, events, ids))
}

/// This mode must call the read-only listing function, not a generic mutating handler.
pub(crate) fn listing(name: &str, v: &Value) -> Option<fn() -> crate::reply::ToolResult> {
    if v["action"].as_str().unwrap_or("list") != "list" {
        return None;
    }
    match name {
        "game_staff_adverts_manage" if v.get("advert").is_none() => Some(super::adverts::list),
        "game_affiliates_manage"
            if v.get("club").is_none() && v.get("confirm_cancel").is_none() =>
        {
            Some(super::club_actions::affiliates_list)
        }
        "game_playable_leagues_manage" if v.get("league").is_none() => {
            Some(super::club_actions::leagues_list)
        }
        _ => None,
    }
}
pub(crate) fn validate_mode(name: &str, v: &Value) -> R<()> {
    match name {
        "game_affiliates_manage" | "game_playable_leagues_manage" => {
            let key = if name == "game_affiliates_manage" {
                "club"
            } else {
                "league"
            };
            let action = v["action"].as_str().unwrap_or("list");
            if action == "list" && v.get(key).is_some() {
                return Err(unavailable("listing does not accept a target"));
            }
            if action != "list" {
                required(v, key)?;
            }
            if action != "cancel" && v.get("confirm_cancel").is_some() {
                return Err(unavailable("confirm_cancel is only valid for cancellation"));
            }
            if action == "cancel" && v["apply"] == true && v["confirm_cancel"] != true {
                return Err(unavailable("confirm_cancel:true required for cancellation"));
            }
        }
        "game_player_follow" => {
            required(v, "player")?;
        }
        "game_staff_adverts_manage" => {
            if v["action"] == "remove" {
                required(v, "advert")?;
            } else if v.get("advert").is_some() {
                return Err(unavailable("advert is only valid for remove"));
            }
        }
        "game_tactic_slot_manage" | "game_team_selection_preset" => {
            if v["action"] == "rename" {
                required(v, "new_name")?;
            } else if v.get("new_name").is_some() {
                return Err(unavailable("new_name is only valid for rename"));
            }
        }
        "game_shortlists_manage" => {
            let action = required(v, "action")?;
            if !matches!(action, "create" | "delete" | "clear") {
                return Err(unavailable(format!("unknown shortlist action {action:?}")));
            }
            required(v, "name")?;
            if action != "delete" && v.get("confirm_delete").is_some_and(|x| !x.is_null()) {
                return Err(unavailable("confirm_delete is only valid for deletion"));
            }
            if action == "delete" && v["apply"] == true && v["confirm_delete"] != true {
                return Err(unavailable("confirm_delete:true required for deletion"));
            }
            if action != "clear" && v.get("confirm_clear").is_some_and(|x| !x.is_null()) {
                return Err(unavailable("confirm_clear is only valid for clearing"));
            }
            if action == "clear" && v["apply"] == true && v["confirm_clear"] != true {
                return Err(unavailable("confirm_clear:true required for clearing"));
            }
        }
        "game_shortlist_manage" => {
            let action = v["action"].as_str().map(str::trim).unwrap_or("add");
            if action.eq_ignore_ascii_case("move")
                || v.get("shortlist").is_some_and(|x| !x.is_null())
            {
                required(v, "shortlist")?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests;
