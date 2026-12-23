//! Director of Football transfer targets & contract delegation (`#409`): read DoF transfer
//! activity / offered DoF actions, add/remove players on `RecruitmentDofTransferTargetCard` (with
//! `apply: false` preview + clean cancel and `apply: true` submit + independent read-back), and
//! delegate own-player contract negotiations to the Director of Football in English and Portuguese.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::club::{MODAL_DIALOG, answer_modal, transfer_activity_read, wait_for_modal};
use crate::game::labels;

fn fold_pt(s: &str) -> String {
    labels::norm(s)
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' | 'è' => 'e',
            'í' | 'ì' | 'î' => 'i',
            'ó' | 'ô' | 'õ' | 'ò' => 'o',
            'ú' | 'ù' | 'û' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}
use crate::game::player_actions;
use crate::game::ui::{
    Element, find, not_confirmed, panel_open, pause, plain, press, shown, wait_for,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const DOF_TARGET_CARD: &str = "RecruitmentDofTransferTargetCard";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DofAction {
    pub(crate) kind: &'static str,
    pub(crate) subkind: Option<&'static str>,
    pub(crate) path: Vec<String>,
    pub(crate) enabled: bool,
}

fn precondition(msg: impl Into<String>, next: impl Into<String>) -> ToolError {
    ToolError::new(Code::PreconditionFailed, Backend::GameBridge, msg, next)
}

fn classify_transfer_subkind(label: &str) -> Option<&'static str> {
    let n = fold_pt(label);
    if n.contains("loan") || n.contains("emprestim") {
        Some("loan")
    } else if n.contains("transfer") {
        Some("transfer")
    } else {
        None
    }
}

/// Classify a player-report action path (EN or PT) into a canonical DoF action.
pub(crate) fn classify_dof_path(path: &[String]) -> Option<(&'static str, Option<&'static str>)> {
    let joined = path
        .iter()
        .map(|s| fold_pt(s))
        .collect::<Vec<_>>()
        .join(" > ");
    let last = path.last().map(|s| fold_pt(s)).unwrap_or_default();

    if joined.contains("remove from transfer target")
        || joined.contains("remover dos alvos de transferencia")
        || joined.contains("remover de alvos de transferencia")
        || joined.contains("cancel transfer target")
    {
        return Some(("remove", None));
    }

    if joined.contains("add as transfer target")
        || joined.contains("adicionar como alvo de transferencia")
        || joined.contains("add to transfer target")
    {
        let sub = classify_transfer_subkind(&last);
        return Some(("add", sub));
    }

    if (joined.contains("dof")
        || joined.contains("dir. desportivo")
        || joined.contains("director desportivo")
        || joined.contains("director of football"))
        && (joined.contains("contract")
            || joined.contains("contrato")
            || joined.contains("negociar")
            || joined.contains("negotiate"))
    {
        return Some(("delegate_contract", None));
    }

    None
}

fn walk_dof_tree(nodes: &[Value], prefix: &[String], out: &mut Vec<DofAction>) {
    for node in nodes {
        let children = node
            .get("children")
            .and_then(Value::as_array)
            .or_else(|| node.get("actions").and_then(Value::as_array));
        let folder_label = node
            .get("folder")
            .and_then(Value::as_str)
            .or_else(|| children.and_then(|_| node.get("action").and_then(Value::as_str)));
        if let (Some(folder), Some(children)) = (folder_label, children) {
            let mut next_prefix = prefix.to_vec();
            next_prefix.push(folder.to_string());
            walk_dof_tree(children, &next_prefix, out);
        } else if let Some(label) = node.get("action").and_then(Value::as_str) {
            let mut path = prefix.to_vec();
            path.push(label.to_string());
            if let Some((kind, subkind)) = classify_dof_path(&path) {
                let enabled = node.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                out.push(DofAction {
                    kind,
                    subkind,
                    path,
                    enabled,
                });
            }
        }
    }
}

pub(crate) fn collect_dof_actions(tree: &[Value]) -> Vec<DofAction> {
    let mut out = Vec::new();
    walk_dof_tree(tree, &[], &mut out);
    out
}

fn actions_json(actions: &[DofAction]) -> Vec<Value> {
    actions
        .iter()
        .map(|a| {
            json!({
                "kind": a.kind,
                "transfer_type": a.subkind,
                "path": a.path,
                "enabled": a.enabled,
            })
        })
        .collect()
}

fn close_dof_card_if_open() -> Result<bool, ToolError> {
    if !panel_open(DOF_TARGET_CARD)? {
        return Ok(false);
    }
    let Some(card) = find(json!({ "name": DOF_TARGET_CARD, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
    else {
        return Ok(false);
    };
    let buttons = shown(json!({ "type": "SIButton", "under": card.path, "limit": 40 }))?;
    if let Some(btn) = buttons
        .iter()
        .find(|b| b.enabled && b.under("cancel-button"))
        .or_else(|| {
            buttons
                .iter()
                .find(|b| b.enabled && b.under("close-button"))
        })
    {
        press(btn)?;
        pause();
    }
    for _ in 0..12 {
        if !panel_open(DOF_TARGET_CARD)? {
            return Ok(true);
        }
        pause();
    }
    Ok(!panel_open(DOF_TARGET_CARD)?)
}

fn select_dof_dropdown(
    card_path: &str,
    frame_anchor: &str,
    wanted: &str,
    field_name: &str,
) -> Result<String, ToolError> {
    let dd = shown(json!({ "type": "SIDropdown", "under": card_path, "limit": 20 }))?
        .into_iter()
        .find(|el| el.under(frame_anchor))
        .ok_or_else(|| {
            precondition(
                format!("{field_name} dropdown ({frame_anchor}) not found on {DOF_TARGET_CARD}"),
                "Inspect RecruitmentDofTransferTargetCard and retry.",
            )
        })?;
    if !dd.enabled {
        return Err(precondition(
            format!("{field_name} dropdown ({frame_anchor}) is disabled on {DOF_TARGET_CARD}"),
            "Omit the disabled field or inspect the card state.",
        ));
    }
    press(&dd)?;
    pause();

    let menu = wait_for(DOF_TARGET_CARD, "dropdown menu opening", || {
        Ok(find(json!({ "name": "FloatingElement", "limit": 4 }))?
            .into_iter()
            .find(|el| el.shown)
            .map(|el| el.path))
    })?;

    let read_visible = |menu: &str| -> Result<Vec<(String, Element)>, ToolError> {
        let rows = shown(json!({ "type": "DropdownRow", "under": menu, "limit": 120 }))?;
        let texts = shown(json!({ "type": "SIText", "under": menu, "limit": 200 }))?;
        let mut out = Vec::new();
        for row in rows {
            let label = texts
                .iter()
                .find(|t| t.path.starts_with(&format!("{}/", row.path)))
                .and_then(plain)
                .or_else(|| plain(&row));
            if let Some(label) = label {
                out.push((label, row));
            }
        }
        Ok(out)
    };

    let wanted_n = fold_pt(wanted);
    let mut seen: Vec<String> = Vec::new();
    let mut record = |opts: &[(String, Element)]| {
        for (lbl, _) in opts {
            if !seen.iter().any(|s| s == lbl) {
                seen.push(lbl.clone());
            }
        }
    };

    let initial = read_visible(&menu)?;
    record(&initial);
    if let Some((lbl, row)) = initial.iter().find(|(l, _)| fold_pt(l) == wanted_n) {
        let chosen = lbl.clone();
        press(row)?;
        pause();
        return Ok(chosen);
    }

    let mut fallback_sub: Option<(f64, String)> = None;
    if let Some(sv) = find(json!({ "type": "SIScrollView", "under": menu, "limit": 4 }))?
        .into_iter()
        .find(|el| el.shown)
    {
        let max = bridge::ui_set_value(&sv.path, json!(0.0))
            .ok()
            .and_then(|v| v["max"].as_f64())
            .unwrap_or(0.0);
        pause();
        let mut offset = 0.0_f64;
        for _ in 0..20 {
            let page = read_visible(&menu)?;
            record(&page);
            if let Some((lbl, row)) = page.iter().find(|(l, _)| fold_pt(l) == wanted_n) {
                let chosen = lbl.clone();
                press(row)?;
                pause();
                return Ok(chosen);
            }
            if fallback_sub.is_none()
                && let Some((lbl, _)) = page.iter().find(|(l, _)| fold_pt(l).contains(&wanted_n))
            {
                fallback_sub = Some((offset, lbl.clone()));
            }
            if offset >= max {
                break;
            }
            offset = (offset + 220.0).min(max);
            if bridge::ui_set_value(&sv.path, json!(offset)).is_err() {
                break;
            }
            pause();
        }
        if let Some((sub_off, ref sub_lbl)) = fallback_sub {
            let _ = bridge::ui_set_value(&sv.path, json!(sub_off));
            pause();
            let page = read_visible(&menu)?;
            if let Some((lbl, row)) = page.iter().find(|(l, _)| l == sub_lbl) {
                let chosen = lbl.clone();
                press(row)?;
                pause();
                return Ok(chosen);
            }
        }
    } else if let Some((lbl, row)) = initial.iter().find(|(l, _)| fold_pt(l).contains(&wanted_n)) {
        let chosen = lbl.clone();
        press(row)?;
        pause();
        return Ok(chosen);
    }

    let _ = press(&dd);
    pause();
    Err(ToolError::invalid(
        format!("no option matching {wanted:?} in {field_name}; available: {seen:?}"),
        "Pass one of the available option labels shown in the error.",
    ))
}

fn read_dof_card_state(card_path: &str) -> Result<Value, ToolError> {
    let texts = shown(json!({ "type": "SIText", "under": card_path, "limit": 80 }))?;
    let val_under = |anchor: &str| -> Option<String> {
        texts
            .iter()
            .filter(|el| el.under(anchor))
            .filter_map(plain)
            .last()
    };
    let buttons = shown(json!({ "type": "SIButton", "under": card_path, "limit": 40 }))?;
    let can_add = buttons
        .iter()
        .any(|b| b.enabled && b.under("add-target-button"));
    Ok(json!({
        "transfer_type": val_under("transfer-type-frame"),
        "playing_time": val_under("agreed-playing-time-frame"),
        "max_transfer_fee": val_under("MaxTransferFeeCashSelectionRemapper"),
        "max_wage": val_under("MaxWageCashSelectionRemapper"),
        "expiry_date": val_under("offer-expiry-frame"),
        "priority": val_under("priority-frame"),
        "can_add": can_add,
    }))
}

fn confirm_modal_if_shown() -> Result<bool, ToolError> {
    if !panel_open(MODAL_DIALOG)? {
        pause();
    }
    if panel_open(MODAL_DIALOG)?
        && let Some(modal) = wait_for_modal()?
    {
        answer_modal(&modal, true)?;
        pause();
        return Ok(true);
    }
    Ok(false)
}

/// The `game_dof_target_manage` tool (#409): read Director of Football transfer activity and
/// offered DoF actions, add or remove a player as a DoF transfer target via
/// `RecruitmentDofTransferTargetCard` (supporting `apply: false` preview + clean cancel and
/// `apply: true` submission + independent read-back), or delegate an own player's contract
/// negotiation to the Director of Football.
pub fn dof_target_manage(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("read");
    if !matches!(action, "read" | "add" | "remove" | "delegate_contract") {
        return Err(ToolError::invalid(
            format!("unknown DoF action {action:?}"),
            "Pass action as read, add, remove, or delegate_contract.",
        ));
    }

    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let transfer_type = arguments
        .get("transfer_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("transfer");
    if !matches!(transfer_type, "transfer" | "loan") {
        return Err(ToolError::invalid(
            format!("unknown transfer_type {transfer_type:?}"),
            "Pass transfer_type as transfer or loan.",
        ));
    }

    let playing_time = arguments
        .get("playing_time")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let priority = arguments
        .get("priority")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if action == "read" {
        let activity = transfer_activity_read(&json!({}))?;
        let player_dof = if let Some(p) = player {
            let menu = player_actions::player_action(&json!({ "player": p }))?;
            let shown_name = menu["player"].as_str().unwrap_or(p).to_string();
            let tree = menu["actions"].as_array().cloned().unwrap_or_default();
            let offered = collect_dof_actions(&tree);
            Some(json!({
                "player": shown_name,
                "dof_actions": actions_json(&offered),
            }))
        } else {
            None
        };
        return Ok(json!({
            "fog_of_war_safe": true,
            "action": "read",
            "transfer_activity": activity,
            "player_dof": player_dof,
        }));
    }

    let Some(player) = player else {
        return Err(ToolError::invalid(
            format!("action {action:?} requires player"),
            "Pass the target player's name.",
        ));
    };

    let menu = player_actions::player_action(&json!({ "player": player }))?;
    let shown_name = menu["player"].as_str().unwrap_or(player).to_string();
    let tree = menu["actions"].as_array().cloned().unwrap_or_default();
    let offered = collect_dof_actions(&tree);

    match action {
        "add" => {
            let matched = offered
                .iter()
                .find(|a| a.kind == "add" && a.subkind == Some(transfer_type))
                .or_else(|| offered.iter().find(|a| a.kind == "add"))
                .ok_or_else(|| {
                    precondition(
                        format!("Add as Transfer Target ({transfer_type}) is not offered for {shown_name}"),
                        "Ensure the player is an external target not already on the transfer targets list; call action: \"read\" with player to inspect offered DoF actions.",
                    )
                    .with_details(json!({ "offered_dof_actions": actions_json(&offered) }))
                })?;
            if !matched.enabled {
                return Err(precondition(
                    format!(
                        "Add as Transfer Target ({:?}) is disabled for {shown_name}",
                        matched.path
                    ),
                    "The game does not allow adding this player as a transfer target right now.",
                ));
            }

            let mut resolved_path = matched.path.clone();
            if let Err(probe_err) = player_actions::player_action(&json!({
                "player": player,
                "path": resolved_path,
                "confirm": false,
            })) {
                if let Some(offered_sub) = probe_err
                    .details
                    .as_ref()
                    .and_then(|d| d.get("offered"))
                    .and_then(Value::as_array)
                {
                    let labels: Vec<String> = offered_sub
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToString::to_string)
                        .collect();
                    let picked = labels
                        .iter()
                        .find(|l| classify_transfer_subkind(l) == Some(transfer_type))
                        .or_else(|| labels.first())
                        .cloned()
                        .ok_or_else(|| {
                            precondition(
                                format!("Add as Transfer Target submenu for {shown_name} offered no {transfer_type} action"),
                                "Inspect the player Transfer menu and retry.",
                            )
                        })?;
                    resolved_path.push(picked);
                } else {
                    return Err(probe_err);
                }
            }
            let _ = player_actions::player_action(&json!({
                "player": player,
                "path": resolved_path,
                "confirm": true,
            }))?;

            let card_path = wait_for(
                DOF_TARGET_CARD,
                "RecruitmentDofTransferTargetCard opening",
                || {
                    Ok(find(json!({ "name": DOF_TARGET_CARD, "limit": 3 }))?
                        .into_iter()
                        .find(|el| el.shown)
                        .map(|el| el.path))
                },
            )?;
            pause();

            let mut applied_fields = serde_json::Map::new();
            let config_res: Result<(), ToolError> = (|| {
                if let Some(pt) = playing_time {
                    let chosen = select_dof_dropdown(
                        &card_path,
                        "agreed-playing-time-frame",
                        pt,
                        "playing_time",
                    )?;
                    applied_fields.insert("playing_time".into(), json!(chosen));
                }
                if let Some(prio) = priority {
                    let chosen =
                        select_dof_dropdown(&card_path, "priority-frame", prio, "priority")?;
                    applied_fields.insert("priority".into(), json!(chosen));
                }
                Ok(())
            })();
            if let Err(err) = config_res {
                let _ = close_dof_card_if_open();
                return Err(err);
            }

            let card_state = read_dof_card_state(&card_path)?;
            if !apply {
                let closed = close_dof_card_if_open()?;
                return Ok(json!({
                    "fog_of_war_safe": true,
                    "action": "add",
                    "dry_run": true,
                    "applied": false,
                    "verified": false,
                    "card_closed": closed,
                    "player": shown_name,
                    "matched_path": resolved_path,
                    "configured": Value::Object(applied_fields),
                    "card": card_state,
                }));
            }

            let submit_btn = shown(json!({ "type": "SIButton", "under": card_path, "limit": 40 }))?
                .into_iter()
                .find(|b| b.enabled && b.under("add-target-button"))
                .ok_or_else(|| {
                    let _ = close_dof_card_if_open();
                    precondition(
                        "Add as Transfer Target button is disabled or missing on RecruitmentDofTransferTargetCard",
                        "Inspect the card fields and retry.",
                    )
                })?;
            press(&submit_btn)?;
            pause();
            let dialog_confirmed = confirm_modal_if_shown()?;

            let mut card_closed = false;
            for _ in 0..16 {
                if !panel_open(DOF_TARGET_CARD)? {
                    card_closed = true;
                    break;
                }
                pause();
            }
            if !card_closed {
                return Err(not_confirmed(
                    DOF_TARGET_CARD,
                    "RecruitmentDofTransferTargetCard did not close after pressing Add as Transfer Target",
                ));
            }

            // Independent read-back on the player's action menu.
            let menu_after = player_actions::player_action(&json!({ "player": player }))?;
            let tree_after = menu_after["actions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let offered_after = collect_dof_actions(&tree_after);
            let verified = offered_after.iter().any(|a| a.kind == "remove")
                || !offered_after
                    .iter()
                    .any(|a| a.kind == "add" && a.subkind == matched.subkind);

            Ok(json!({
                "fog_of_war_safe": true,
                "action": "add",
                "dry_run": false,
                "applied": true,
                "verified": verified,
                "dialog_confirmed": dialog_confirmed,
                "card_closed": card_closed,
                "player": shown_name,
                "matched_path": resolved_path,
                "configured": Value::Object(applied_fields),
                "card": card_state,
                "dof_actions_after": actions_json(&offered_after),
            }))
        }
        "remove" | "delegate_contract" => {
            let matched = offered
                .iter()
                .find(|a| a.kind == action)
                .ok_or_else(|| {
                    precondition(
                        format!("DoF action {action:?} is not offered for {shown_name}"),
                        "Call game_dof_target_manage with action: \"read\" and player to inspect offered DoF actions.",
                    )
                    .with_details(json!({ "offered_dof_actions": actions_json(&offered) }))
                })?;
            if !matched.enabled {
                return Err(precondition(
                    format!(
                        "DoF action {action:?} ({:?}) is disabled for {shown_name}",
                        matched.path
                    ),
                    "The game does not allow this DoF action right now.",
                ));
            }
            if !apply {
                return Ok(json!({
                    "fog_of_war_safe": true,
                    "action": action,
                    "dry_run": true,
                    "applied": false,
                    "verified": false,
                    "player": shown_name,
                    "matched_path": matched.path,
                    "enabled": true,
                    "offered_dof_actions": actions_json(&offered),
                }));
            }

            let res = player_actions::player_action(&json!({
                "player": player,
                "path": matched.path,
                "confirm": true,
            }))?;
            let dialog_confirmed = confirm_modal_if_shown()?;

            let menu_after = player_actions::player_action(&json!({ "player": player }))?;
            let tree_after = menu_after["actions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let offered_after = collect_dof_actions(&tree_after);
            let verified = if action == "remove" {
                !offered_after.iter().any(|a| a.kind == "remove")
            } else {
                res["ran"].as_bool().unwrap_or(false)
            };

            Ok(json!({
                "fog_of_war_safe": true,
                "action": action,
                "dry_run": false,
                "applied": true,
                "verified": verified,
                "dialog_confirmed": dialog_confirmed,
                "player": shown_name,
                "matched_path": matched.path,
                "action_result": res,
                "dof_actions_after": actions_json(&offered_after),
            }))
        }
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_en_and_pt_dof_paths() {
        assert_eq!(
            classify_dof_path(&[
                "Transfer".into(),
                "Add as Transfer Target".into(),
                "Transfer".into()
            ]),
            Some(("add", Some("transfer")))
        );
        assert_eq!(
            classify_dof_path(&[
                "Transferência".into(),
                "Adicionar como Alvo de Transferência".into(),
                "Transferência".into()
            ]),
            Some(("add", Some("transfer")))
        );
        assert_eq!(
            classify_dof_path(&[
                "Transferência".into(),
                "Adicionar como Alvo de Transferência".into(),
                "Empréstimo".into()
            ]),
            Some(("add", Some("loan")))
        );
        assert_eq!(
            classify_dof_path(&["Transfer".into(), "Remove from Transfer Targets".into()]),
            Some(("remove", None))
        );
        assert_eq!(
            classify_dof_path(&[
                "Transferência".into(),
                "Remover dos Alvos de Transferência".into()
            ]),
            Some(("remove", None))
        );
        assert_eq!(
            classify_dof_path(&["Contract".into(), "DoF To Negotiate Contract".into()]),
            Some(("delegate_contract", None))
        );
        assert_eq!(
            classify_dof_path(&[
                "Contrato".into(),
                "Pedir ao Dir. Desportivo para negociar".into()
            ]),
            Some(("delegate_contract", None))
        );
    }

    #[test]
    fn collects_nested_dof_actions() {
        let tree = vec![json!({
            "action": "Transfer",
            "enabled": true,
            "children": [
                {
                    "folder": "Add as Transfer Target",
                    "actions": [
                        { "action": "Transfer", "enabled": true },
                        { "action": "Loan", "enabled": false }
                    ]
                }
            ]
        })];
        let found = collect_dof_actions(&tree);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].kind, "add");
        assert_eq!(found[0].subkind, Some("transfer"));
        assert!(found[0].enabled);
        assert_eq!(found[1].subkind, Some("loan"));
        assert!(!found[1].enabled);
    }

    #[test]
    fn rejects_invalid_arguments_before_bridge() {
        let err = dof_target_manage(&json!({ "action": "bogus" })).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        let err = dof_target_manage(&json!({ "action": "add" })).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        let err = dof_target_manage(
            &json!({ "action": "add", "player": "Haaland", "transfer_type": "swap" }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
    }
}
