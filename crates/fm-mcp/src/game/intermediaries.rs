//! Intermediaries (`#408`): list available intermediaries for an own squad player via
//! `HireAnIntermediaryCard` (`SIVisible_ValidOffers` / `SIVisible_NoValidOffers`), preview a
//! selection safely (`apply: false`, closing via `CancelButton`), or hire a chosen intermediary
//! (`apply: true`, confirming via `ConfirmButton` + independent menu read-back) in English and
//! Portuguese.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::game::club::{MODAL_DIALOG, answer_modal, wait_for_modal};
use crate::game::labels;
use crate::game::player_actions;
use crate::game::ui::{
    Element, find, not_confirmed, panel_open, pause, plain, press, shown, wait_for,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const HIRE_INTERMEDIARY_CARD: &str = "HireAnIntermediaryCard";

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

fn precondition(msg: impl Into<String>, next: impl Into<String>) -> ToolError {
    ToolError::new(Code::PreconditionFailed, Backend::GameBridge, msg, next)
}

/// Match the Transfer-folder menu item that opens `HireAnIntermediaryCard` in EN or PT.
pub(crate) fn is_hire_intermediary_label(label: &str) -> bool {
    let n = fold_pt(label);
    (n.contains("intermediar"))
        && (n.contains("hire")
            || n.contains("contratar")
            || n.contains("sell")
            || n.contains("vender"))
}

fn find_intermediary_path_in_tree(
    nodes: &[Value],
    prefix: &[String],
) -> Option<(Vec<String>, bool)> {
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
            let mut next = prefix.to_vec();
            next.push(folder.to_string());
            if let Some(found) = find_intermediary_path_in_tree(children, &next) {
                return Some(found);
            }
        } else if let Some(label) = node.get("action").and_then(Value::as_str)
            && is_hire_intermediary_label(label)
        {
            let mut path = prefix.to_vec();
            path.push(label.to_string());
            let enabled = node.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            return Some((path, enabled));
        }
    }
    None
}

/// Parse intermediary offer rows rendered under `HireAnIntermediaryCard`'s `table` `SIScrollView`.
/// Row `i` lives under `<scroll>/0/{i}/<col>/...` where columns 1..=6 are:
/// 1 = agent, 2 = scope, 3 = turnaround, 4 = offer_type, 5 = fee, 6 = expected_offer_value.
pub(crate) fn parse_intermediary_offers(texts: &[Element], scroll_path: &str) -> Vec<Value> {
    let prefix = format!("{scroll_path}/0/");
    let mut by_row: BTreeMap<usize, BTreeMap<usize, String>> = BTreeMap::new();
    for el in texts {
        let Some(rest) = el.path.strip_prefix(&prefix) else {
            continue;
        };
        let mut parts = rest.split('/');
        let Some(row_idx) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            continue;
        };
        let Some(col_idx) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            continue;
        };
        let Some(val) = plain(el) else {
            continue;
        };
        by_row
            .entry(row_idx)
            .or_default()
            .entry(col_idx)
            .or_insert(val);
    }

    let mut out = Vec::new();
    for (row_idx, cols) in by_row {
        let agent = cols.get(&1).cloned();
        let scope = cols.get(&2).cloned();
        let turnaround = cols.get(&3).cloned();
        let offer_type = cols.get(&4).cloned();
        let fee = cols.get(&5).cloned();
        let expected_offer_value = cols.get(&6).cloned();
        if agent.is_none() && expected_offer_value.is_none() {
            continue;
        }
        out.push(json!({
            "index": row_idx,
            "agent": agent,
            "scope": scope,
            "turnaround": turnaround,
            "offer_type": offer_type,
            "fee": fee,
            "expected_offer_value": expected_offer_value,
        }));
    }
    out
}

fn close_intermediary_card_if_open() -> Result<bool, ToolError> {
    if !panel_open(HIRE_INTERMEDIARY_CARD)? {
        return Ok(false);
    }
    let Some(card) = find(json!({ "name": HIRE_INTERMEDIARY_CARD, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
    else {
        return Ok(false);
    };
    let buttons = shown(json!({ "type": "SIButton", "under": card.path, "limit": 40 }))?;
    if let Some(btn) = buttons
        .iter()
        .find(|b| b.enabled && b.under("CancelButton"))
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
        if !panel_open(HIRE_INTERMEDIARY_CARD)? {
            return Ok(true);
        }
        pause();
    }
    Ok(!panel_open(HIRE_INTERMEDIARY_CARD)?)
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

fn read_card_snapshot(card_path: &str) -> Result<(bool, Option<String>, Value), ToolError> {
    let texts = shown(json!({ "type": "SIText", "under": card_path, "limit": 160 }))?;
    let scrolls = find(json!({ "type": "SIScrollView", "under": card_path, "limit": 10 }))?;
    let table_scroll = scrolls
        .into_iter()
        .find(|el| el.shown && el.under("table") && el.under("SIVisible_ValidOffers"));

    let has_valid_offers =
        texts.iter().any(|el| el.under("SIVisible_ValidOffers")) || table_scroll.is_some();
    let recruiter_name = texts
        .iter()
        .find(|el| el.name.as_deref() == Some("TextecruiterName"))
        .and_then(plain);
    let recruiter_role = texts
        .iter()
        .find(|el| el.name.as_deref() == Some("TextJobType"))
        .and_then(plain);
    let dof_message = texts
        .iter()
        .find(|el| el.name.as_deref() == Some("DoFMessage"))
        .and_then(plain);
    let no_offers_title = if !has_valid_offers {
        texts
            .iter()
            .find(|el| el.under("Title") && el.under("SIVisible_NoValidOffers"))
            .and_then(plain)
    } else {
        None
    };

    let (offers, scroll_path) = if let Some(sv) = table_scroll {
        let parsed = parse_intermediary_offers(&texts, &sv.path);
        (parsed, Some(sv.path))
    } else {
        (Vec::new(), None)
    };

    let snap = json!({
        "has_valid_offers": has_valid_offers && !offers.is_empty(),
        "recruiter_name": recruiter_name,
        "recruiter_role": recruiter_role,
        "dof_message": dof_message,
        "no_offers_title": no_offers_title,
        "count": offers.len(),
        "offers": offers,
    });
    Ok((
        has_valid_offers
            && !snap["offers"]
                .as_array()
                .map(|a| a.is_empty())
                .unwrap_or(true),
        scroll_path,
        snap,
    ))
}

/// The `game_intermediary_manage` tool (#408): inspect available intermediaries for an own squad
/// player (`action: "list"`), preview hiring a specific intermediary (`action: "hire"`,
/// `apply: false`, closing cleanly via `CancelButton`), or confirm hiring the selected intermediary
/// (`action: "hire"`, `apply: true`, with independent read-back) in English and Portuguese.
pub fn intermediary_manage(arguments: &Value) -> ToolResult {
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid("player is required", "Pass the own squad player's name.")
        })?;

    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("list");
    if !matches!(action, "list" | "hire") {
        return Err(ToolError::invalid(
            format!("unknown intermediary action {action:?}"),
            "Pass action as list or hire.",
        ));
    }

    let index = arguments
        .get("index")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    let agent_filter = arguments
        .get("agent")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if action == "hire" && index.is_none() && agent_filter.is_none() {
        return Err(ToolError::invalid(
            "action \"hire\" requires index or agent",
            "Call action: \"list\" first, then pass index (0-based) or agent name substring.",
        ));
    }

    let menu = player_actions::player_action(&json!({ "player": player }))?;
    let shown_name = menu["player"].as_str().unwrap_or(player).to_string();
    let tree = menu["actions"].as_array().cloned().unwrap_or_default();
    let Some((matched_path, enabled)) = find_intermediary_path_in_tree(&tree, &[]) else {
        return Err(precondition(
            format!("Hire An Intermediary To Sell Player is not offered for {shown_name}"),
            "Only own squad players eligible to be offered via an intermediary expose this action.",
        ));
    };
    if !enabled {
        return Err(precondition(
            format!("Hire An Intermediary ({matched_path:?}) is disabled for {shown_name}"),
            "The player cannot currently be sold via an intermediary (for example, recently hired or already leaving).",
        ));
    }

    let open_res = player_actions::player_action(&json!({
        "player": player,
        "path": matched_path,
        "confirm": true,
    }))?;

    let card_path = wait_for(
        HIRE_INTERMEDIARY_CARD,
        "HireAnIntermediaryCard opening",
        || {
            Ok(find(json!({ "name": HIRE_INTERMEDIARY_CARD, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown)
                .map(|el| el.path))
        },
    )?;
    pause();

    let (has_offers, scroll_path, snap) = read_card_snapshot(&card_path)?;

    if action == "list" {
        let closed = close_intermediary_card_if_open()?;
        return Ok(json!({
            "fog_of_war_safe": true,
            "action": "list",
            "dry_run": !apply,
            "applied": false,
            "card_closed": closed,
            "player": shown_name,
            "matched_path": matched_path,
            "dialog_title": open_res["dialog_title"],
            "has_valid_offers": snap["has_valid_offers"],
            "recruiter_name": snap["recruiter_name"],
            "recruiter_role": snap["recruiter_role"],
            "dof_message": snap["dof_message"],
            "no_offers_title": snap["no_offers_title"],
            "count": snap["count"],
            "offers": snap["offers"],
        }));
    }

    if !has_offers {
        let closed = close_intermediary_card_if_open()?;
        return Err(precondition(
            format!("no intermediary offers are currently available for {shown_name}"),
            "Inspect dof_message in details (for example, injured or unwanted players may have no offers).",
        )
        .with_details(json!({
            "card_closed": closed,
            "no_offers_title": snap["no_offers_title"],
            "dof_message": snap["dof_message"],
        })));
    }

    let offers = snap["offers"].as_array().cloned().unwrap_or_default();
    let chosen_offer = if let Some(idx) = index {
        offers
            .iter()
            .find(|o| o["index"].as_u64() == Some(idx as u64))
            .cloned()
    } else if let Some(want_agent) = agent_filter {
        let q = fold_pt(want_agent);
        offers
            .iter()
            .find(|o| o["agent"].as_str().is_some_and(|a| fold_pt(a).contains(&q)))
            .cloned()
    } else {
        None
    };

    let Some(chosen) = chosen_offer else {
        let _ = close_intermediary_card_if_open();
        return Err(ToolError::invalid(
            format!(
                "requested intermediary not found among {} offer(s)",
                offers.len()
            ),
            "Pass a valid 0-based index or agent name from action: \"list\".",
        )
        .with_details(json!({ "offers": offers })));
    };

    let row_idx = chosen["index"].as_u64().unwrap_or(0) as usize;
    let Some(sv_path) = scroll_path else {
        let _ = close_intermediary_card_if_open();
        return Err(not_confirmed(
            HIRE_INTERMEDIARY_CARD,
            "intermediary offers table scroll view disappeared",
        ));
    };

    let row_prefix = format!("{sv_path}/0/{row_idx}/");
    let texts = shown(json!({ "type": "SIText", "under": sv_path, "limit": 160 }))?;
    let Some(row_cell) = texts.iter().find(|el| el.path.starts_with(&row_prefix)) else {
        let _ = close_intermediary_card_if_open();
        return Err(not_confirmed(
            HIRE_INTERMEDIARY_CARD,
            &format!("intermediary row {row_idx} is not rendered"),
        ));
    };
    press(row_cell)?;
    pause();

    let confirm_btn = shown(json!({ "type": "SIButton", "under": card_path, "limit": 40 }))?
        .into_iter()
        .find(|b| b.enabled && b.under("ConfirmButton") && b.under("SIVisible_ValidOffers"));
    let can_confirm = confirm_btn.is_some();

    if !apply {
        let closed = close_intermediary_card_if_open()?;
        return Ok(json!({
            "fog_of_war_safe": true,
            "action": "hire",
            "dry_run": true,
            "applied": false,
            "verified": false,
            "card_closed": closed,
            "can_confirm": can_confirm,
            "player": shown_name,
            "selected_offer": chosen,
            "offers": offers,
        }));
    }

    let Some(btn) = confirm_btn else {
        let _ = close_intermediary_card_if_open();
        return Err(precondition(
            "ConfirmButton remained disabled after selecting intermediary offer",
            "Inspect HireAnIntermediaryCard and retry.",
        ));
    };
    press(&btn)?;
    pause();
    let dialog_confirmed = confirm_modal_if_shown()?;

    let mut card_closed = false;
    for _ in 0..16 {
        if !panel_open(HIRE_INTERMEDIARY_CARD)? {
            card_closed = true;
            break;
        }
        pause();
    }
    if !card_closed {
        return Err(not_confirmed(
            HIRE_INTERMEDIARY_CARD,
            "HireAnIntermediaryCard did not close after confirming intermediary hire",
        ));
    }

    // Independent read-back on the player's action menu.
    let menu_after = player_actions::player_action(&json!({ "player": player }))?;
    let tree_after = menu_after["actions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let after_entry = find_intermediary_path_in_tree(&tree_after, &[]);
    let verified = match after_entry {
        None => true,
        Some((_, still_enabled)) => !still_enabled,
    };

    Ok(json!({
        "fog_of_war_safe": true,
        "action": "hire",
        "dry_run": false,
        "applied": true,
        "verified": verified,
        "dialog_confirmed": dialog_confirmed,
        "card_closed": card_closed,
        "player": shown_name,
        "selected_offer": chosen,
        "intermediary_action_still_offered": after_entry.is_some(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_en_and_pt_intermediary_labels() {
        assert!(is_hire_intermediary_label(
            "Hire An Intermediary To Sell Player"
        ));
        assert!(is_hire_intermediary_label(
            "Contratar intermediário para vender jogador"
        ));
        assert!(!is_hire_intermediary_label("Offer via TransferRoom"));
    }

    #[test]
    fn finds_nested_intermediary_entry_in_menu_tree() {
        let tree = vec![json!({
            "action": "Transferência",
            "enabled": true,
            "children": [
                { "action": "Oferecer via TransferRoom", "enabled": true },
                { "action": "Contratar intermediário para vender jogador", "enabled": true }
            ]
        })];
        let found = find_intermediary_path_in_tree(&tree, &[]).unwrap();
        assert_eq!(
            found.0,
            vec![
                "Transferência",
                "Contratar intermediário para vender jogador"
            ]
        );
        assert!(found.1);
    }

    #[test]
    fn parses_live_intermediary_offer_rows() {
        let mk = |path: &str, text: &str| {
            Element::parse(&json!({
                "path": path,
                "type": "SIText",
                "text": text,
                "shown": true,
                "enabled": true,
            }))
        };
        let sv = "0/9/0/table";
        let texts = vec![
            mk("0/9/0/table/0/0/1/0/0", "<link=\"0\">Tang Ming</link>"),
            mk("0/9/0/table/0/0/2/0", "Worldwide Agent"),
            mk("0/9/0/table/0/0/3/0", "2 days"),
            mk("0/9/0/table/0/0/4/0", "Transfer"),
            mk("0/9/0/table/0/0/5/0", "9%"),
            mk("0/9/0/table/0/0/6/0", "€78M - €88M"),
            mk("0/9/0/table/0/1/1/0", "George Matheson"),
            mk("0/9/0/table/0/1/2/0", "Continental Agent"),
            mk("0/9/0/table/0/1/3/0", "Tomorrow Evening"),
            mk("0/9/0/table/0/1/4/0", "Transfer"),
            mk("0/9/0/table/0/1/5/0", "8%"),
            mk("0/9/0/table/0/1/6/0", "€80M - €87M"),
        ];
        let offers = parse_intermediary_offers(&texts, sv);
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0]["agent"], "Tang Ming");
        assert_eq!(offers[0]["fee"], "9%");
        assert_eq!(offers[0]["expected_offer_value"], "€78M - €88M");
        assert_eq!(offers[1]["agent"], "George Matheson");
        assert_eq!(offers[1]["turnaround"], "Tomorrow Evening");
    }

    #[test]
    fn rejects_invalid_arguments_before_bridge() {
        let err = intermediary_manage(&json!({})).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        let err = intermediary_manage(&json!({ "player": "Rice", "action": "bogus" })).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        let err = intermediary_manage(&json!({ "player": "Rice", "action": "hire" })).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
    }
}
