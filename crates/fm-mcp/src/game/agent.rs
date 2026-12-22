//! Agent pre-negotiation interactions (`#416`): list offered agent actions on a player's report,
//! preview availability/market-interest/contract-discussion/salvage-talks actions safely
//! (`apply: false`), and drive the resulting `QuickChatDynamicCard` (or
//! `PlayerAndAgentMeetingDynamicCard`) conversation while extracting structured agent info and
//! demand/interest lines in both English and Portuguese.

use serde_json::{Value, json};

use crate::game::career;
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
use crate::game::ui;
use crate::reply::{Backend, Code, ToolError, ToolResult};

const VALID_ACTIONS: [&str; 5] = [
    "list",
    "availability",
    "market_interest",
    "discuss_contract",
    "salvage_talks",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentAction {
    pub(crate) kind: &'static str,
    pub(crate) path: Vec<String>,
    pub(crate) enabled: bool,
}

/// Classify a player-report menu label (EN or PT) into a canonical agent interaction kind.
pub(crate) fn classify_agent_action(folder: Option<&str>, label: &str) -> Option<&'static str> {
    let n = fold_pt(label);
    let folder_n = folder.map(fold_pt);
    let mentions_agent = n.contains("agent") || n.contains("agente");

    if mentions_agent && (n.contains("availab") || n.contains("disponib")) {
        return Some("availability");
    }
    if mentions_agent
        && (n.contains("market interest")
            || n.contains("interesse do mercado")
            || n.contains("interesse no mercado"))
    {
        return Some("market_interest");
    }
    if mentions_agent
        && (n.contains("contract") || n.contains("contrato"))
        && (n.contains("discuss")
            || n.contains("discutir")
            || n.contains("new contract")
            || n.contains("novo contrato"))
    {
        return Some("discuss_contract");
    }
    let in_contract_folder = folder_n
        .as_deref()
        .is_some_and(|f| f.contains("contract") || f.contains("contrato"));
    if (n.contains("salvage")
        || n.contains("retomar")
        || n.contains("reabrir")
        || n.contains("reconcil"))
        && (mentions_agent
            || in_contract_folder
            || n.contains("talk")
            || n.contains("negocia")
            || n.contains("contract")
            || n.contains("contrato"))
    {
        return Some("salvage_talks");
    }
    if mentions_agent {
        return Some("other");
    }
    None
}

fn walk_action_tree(nodes: &[Value], prefix: &[String], out: &mut Vec<AgentAction>) {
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
            walk_action_tree(children, &next_prefix, out);
        } else if let Some(label) = node.get("action").and_then(Value::as_str) {
            let parent = prefix.last().map(String::as_str);
            if let Some(kind) = classify_agent_action(parent, label) {
                let mut path = prefix.to_vec();
                path.push(label.to_string());
                let enabled = node.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                out.push(AgentAction {
                    kind,
                    path,
                    enabled,
                });
            }
        }
    }
}

/// Collect all agent-related actions from a `game_player_action` menu tree.
pub(crate) fn collect_agent_actions(tree: &[Value]) -> Vec<AgentAction> {
    let mut out = Vec::new();
    walk_action_tree(tree, &[], &mut out);
    out
}

fn actions_json(actions: &[AgentAction]) -> Vec<Value> {
    actions
        .iter()
        .map(|a| {
            json!({
                "kind": a.kind,
                "path": a.path,
                "enabled": a.enabled,
            })
        })
        .collect()
}

/// Extract structured agent metadata and demand/interest lines from `QuickChatDynamicCard` prompts
/// in both English and Portuguese.
pub(crate) fn extract_agent_summary(prompts: &[String]) -> Value {
    let mut agent_name: Option<String> = None;
    let mut agent_role: Option<String> = None;
    let mut influence: Option<String> = None;
    let mut relationship: Option<String> = None;
    let mut demand_lines: Vec<String> = Vec::new();

    for (idx, line) in prompts.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let n = fold_pt(trimmed);

        if agent_role.is_none()
            && (n.contains("'s agent")
                || n.starts_with("agente de ")
                || n.starts_with("agente do "))
        {
            agent_role = Some(trimmed.to_string());
            if idx > 0 && agent_name.is_none() {
                let prev = prompts[idx - 1].trim();
                if !prev.is_empty() && prev.len() <= 60 {
                    agent_name = Some(prev.to_string());
                }
            }
        }

        if influence.is_none()
            && (n.ends_with(" agent") || n.starts_with("agente "))
            && agent_role.as_deref() != Some(trimmed)
        {
            influence = Some(trimmed.to_string());
        }

        if relationship.is_none()
            && (n.contains("relationship")
                || n.contains("relacao")
                || n.contains("opinion of you")
                || n.contains("opiniao")
                || n.contains("respects you")
                || n.contains("respeita"))
            && trimmed.len() <= 120
            && trimmed != "RELATIONSHIP"
            && trimmed != "RELACIONAMENTO"
        {
            relationship = Some(trimmed.to_string());
        }

        let is_demand_line = trimmed.contains('€')
            || trimmed.contains('£')
            || trimmed.contains('$')
            || n.contains("wage")
            || n.contains("salario")
            || n.contains("salary")
            || n.contains("agent fee")
            || n.contains("comissao")
            || n.contains("transfer fee")
            || n.contains("verba")
            || n.contains("asking price")
            || n.contains("release clause")
            || n.contains("clausula")
            || n.contains("per week")
            || n.contains("p/w")
            || n.contains("por semana")
            || n.contains("interested in joining")
            || n.contains("interessado em")
            || n.contains("not interested")
            || n.contains("nao esta interessado")
            || n.contains("willing to")
            || n.contains("disposto a")
            || n.contains("reluctant")
            || n.contains("relutante")
            || n.contains("demands")
            || n.contains("exigencias")
            || n.contains("market interest")
            || n.contains("interesse do mercado")
            || n.contains("clubs are interested")
            || n.contains("clubes interessados");

        if is_demand_line && !demand_lines.iter().any(|seen| seen == trimmed) {
            demand_lines.push(trimmed.to_string());
        }
    }

    json!({
        "agent_name": agent_name,
        "agent_role": agent_role,
        "influence": influence,
        "relationship": relationship,
        "demand_lines": demand_lines,
    })
}

fn meeting_card_open() -> Result<bool, ToolError> {
    let panels = ui::open_panels()?;
    Ok(panels
        .iter()
        .any(|p| p == "QuickChatDynamicCard" || p == "PlayerAndAgentMeetingDynamicCard"))
}

/// The `game_agent_interact` tool (#416): list offered agent interactions on a player's report,
/// preview an interaction (`apply: false`), or open and step through an agent pre-negotiation chat
/// (`availability`, `market_interest`, `discuss_contract`, `salvage_talks`) in English or
/// Portuguese, returning structured agent metadata, prompts, dialogue options, and demand lines.
pub fn agent_interact(arguments: &Value) -> ToolResult {
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player is required",
                "Pass the player's name (external or own squad).",
            )
        })?;

    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("list");

    if !VALID_ACTIONS.contains(&action) {
        return Err(ToolError::invalid(
            format!("unknown agent interaction action {action:?}"),
            "Pass action as list, availability, market_interest, discuss_contract, or salvage_talks.",
        ));
    }

    let choices: Vec<Value> = match arguments.get("choices") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => {
            return Err(ToolError::invalid(
                "choices must be an array of 0-based option indices or option label substrings",
                "Pass choices as e.g. [0] or [\"very keen\"].",
            ));
        }
    };
    let close = arguments
        .get("close")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    // If apply: true and an agent quick-chat / meeting card is already open with choices or close,
    // continue the active conversation directly without re-opening the player actions menu.
    if apply && action != "list" && (!choices.is_empty() || close) && meeting_card_open()? {
        let chat = career::meeting_interact(&choices, close)?;
        let prompts: Vec<String> = chat["final_prompts"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let summary = extract_agent_summary(&prompts);
        return Ok(json!({
            "fog_of_war_safe": true,
            "player": player,
            "action": action,
            "continued_open_chat": true,
            "applied": true,
            "open": chat["open"],
            "closed": chat["closed"],
            "concluded": chat["concluded"],
            "panel": chat["panel"],
            "rounds": chat["rounds"],
            "ended_with": chat["ended_with"],
            "agent_summary": summary,
            "prompts": prompts,
            "groups": chat["groups"],
            "transcript": chat["transcript"],
        }));
    }

    let menu = player_actions::player_action(&json!({ "player": player }))?;
    let shown_name = menu["player"].as_str().unwrap_or(player).to_string();
    let tree = menu["actions"].as_array().cloned().unwrap_or_default();
    let offered = collect_agent_actions(&tree);

    if action == "list" {
        return Ok(json!({
            "fog_of_war_safe": true,
            "player": shown_name,
            "action": "list",
            "count": offered.len(),
            "agent_actions": actions_json(&offered),
        }));
    }

    let Some(matched) = offered.iter().find(|a| a.kind == action) else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("agent action {action:?} is not offered for {shown_name}"),
            "Call game_agent_interact with action: \"list\" to see which agent interactions the game offers for this player.",
        )
        .with_details(json!({ "offered_agent_actions": actions_json(&offered) })));
    };

    if !matched.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "agent action {action:?} ({:?}) is offered for {shown_name} but currently disabled",
                matched.path
            ),
            "The game does not allow this agent interaction right now (for example, recently asked or no active agent).",
        )
        .with_details(json!({
            "matched_path": matched.path,
            "offered_agent_actions": actions_json(&offered),
        })));
    }

    if !apply {
        return Ok(json!({
            "fog_of_war_safe": true,
            "dry_run": true,
            "applied": false,
            "player": shown_name,
            "action": action,
            "matched_path": matched.path,
            "enabled": true,
            "offered_agent_actions": actions_json(&offered),
            "next_step": "Re-run with apply: true (and optional choices / close) to start the agent conversation.",
        }));
    }

    let trigger = player_actions::player_action(&json!({
        "player": player,
        "path": matched.path,
        "confirm": true,
    }))?;

    // Wait briefly if QuickChatDynamicCard / PlayerAndAgentMeetingDynamicCard is still mounting.
    let mut open_now = meeting_card_open()?;
    if !open_now {
        for _ in 0..10 {
            ui::pause();
            if meeting_card_open()? {
                open_now = true;
                break;
            }
        }
    }

    if !open_now {
        return Ok(json!({
            "fog_of_war_safe": true,
            "dry_run": false,
            "applied": true,
            "opened_chat": false,
            "player": shown_name,
            "action": action,
            "matched_path": matched.path,
            "action_result": trigger,
        }));
    }

    let chat = career::meeting_interact(&choices, close)?;
    let mut all_prompts: Vec<String> = Vec::new();
    if let Some(transcript) = chat["transcript"].as_array() {
        for step in transcript {
            if let Some(ps) = step["prompts"].as_array() {
                for p in ps.iter().filter_map(Value::as_str) {
                    if !all_prompts.iter().any(|s| s == p) {
                        all_prompts.push(p.to_string());
                    }
                }
            }
        }
    }
    let final_prompts: Vec<String> = chat["final_prompts"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    for p in &final_prompts {
        if !all_prompts.iter().any(|s| s == p) {
            all_prompts.push(p.clone());
        }
    }
    let summary = extract_agent_summary(&all_prompts);

    Ok(json!({
        "fog_of_war_safe": true,
        "dry_run": false,
        "applied": true,
        "opened_chat": true,
        "player": shown_name,
        "action": action,
        "matched_path": matched.path,
        "open": chat["open"],
        "closed": chat["closed"],
        "concluded": chat["concluded"],
        "panel": chat["panel"],
        "rounds": chat["rounds"],
        "ended_with": chat["ended_with"],
        "agent_summary": summary,
        "prompts": final_prompts,
        "groups": chat["groups"],
        "transcript": chat["transcript"],
        "next_step": if chat["open"].as_bool().unwrap_or(false) {
            "QuickChatDynamicCard is open; call game_agent_interact with apply: true and choices (0-based index or label substring) or close: true."
        } else {
            "Agent interaction completed and closed."
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_en_and_pt_agent_actions() {
        assert_eq!(
            classify_agent_action(None, "Ask Agent About Availability"),
            Some("availability")
        );
        assert_eq!(
            classify_agent_action(None, "Perguntar a agente sobre disponibilidade"),
            Some("availability")
        );
        assert_eq!(
            classify_agent_action(Some("Transfer"), "Ask Agent About Market Interest"),
            Some("market_interest")
        );
        assert_eq!(
            classify_agent_action(
                Some("Transferência"),
                "Perguntar a agente sobre o interesse do mercado"
            ),
            Some("market_interest")
        );
        assert_eq!(
            classify_agent_action(None, "Discuss New Contract With Agent"),
            Some("discuss_contract")
        );
        assert_eq!(
            classify_agent_action(None, "Discutir novo contrato com agente"),
            Some("discuss_contract")
        );
        assert_eq!(
            classify_agent_action(Some("Contract"), "Ask Agent To Salvage Talks"),
            Some("salvage_talks")
        );
        assert_eq!(
            classify_agent_action(Some("Contrato"), "Pedir ao agente para retomar negociações"),
            Some("salvage_talks")
        );
        assert_eq!(
            classify_agent_action(Some("Transfer"), "Make an Offer"),
            None
        );
    }

    #[test]
    fn collects_nested_agent_actions_from_menu_tree() {
        let tree = vec![
            json!({ "action": "Ask Agent About Availability", "enabled": true }),
            json!({
                "action": "Transfer",
                "enabled": true,
                "children": [
                    { "action": "Make an Offer", "enabled": true },
                    { "action": "Ask Agent About Market Interest", "enabled": false }
                ]
            }),
            json!({
                "folder": "Contrato",
                "actions": [
                    { "action": "Discutir novo contrato com agente", "enabled": true }
                ]
            }),
        ];
        let found = collect_agent_actions(&tree);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].kind, "availability");
        assert_eq!(found[0].path, vec!["Ask Agent About Availability"]);
        assert!(found[0].enabled);
        assert_eq!(found[1].kind, "market_interest");
        assert_eq!(
            found[1].path,
            vec!["Transfer", "Ask Agent About Market Interest"]
        );
        assert!(!found[1].enabled);
        assert_eq!(found[2].kind, "discuss_contract");
        assert_eq!(
            found[2].path,
            vec!["Contrato", "Discutir novo contrato com agente"]
        );
    }

    #[test]
    fn extracts_en_and_pt_agent_summary_and_demands() {
        let en = vec![
            "Mikkel Holberg".to_string(),
            "Haaland's agent".to_string(),
            "Regional Agent".to_string(),
            "No relationship with you".to_string(),
            "Agent could demand a comparatively high agent fee.".to_string(),
            "He would expect around €350K p/w and a €120M transfer fee.".to_string(),
        ];
        let s_en = extract_agent_summary(&en);
        assert_eq!(s_en["agent_name"], "Mikkel Holberg");
        assert_eq!(s_en["agent_role"], "Haaland's agent");
        assert_eq!(s_en["influence"], "Regional Agent");
        assert_eq!(s_en["relationship"], "No relationship with you");
        assert_eq!(s_en["demand_lines"].as_array().unwrap().len(), 2);

        let pt = vec![
            "Mikkel Holberg".to_string(),
            "Agente de Haaland".to_string(),
            "Agente regional".to_string(),
            "Sem relação consigo".to_string(),
            "O agente é capaz de exigir uma comissão alta como parte do negócio.".to_string(),
        ];
        let s_pt = extract_agent_summary(&pt);
        assert_eq!(s_pt["agent_name"], "Mikkel Holberg");
        assert_eq!(s_pt["agent_role"], "Agente de Haaland");
        assert_eq!(s_pt["influence"], "Agente regional");
        assert_eq!(s_pt["relationship"], "Sem relação consigo");
        assert_eq!(s_pt["demand_lines"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn rejects_invalid_arguments_before_bridge() {
        let err = agent_interact(&json!({})).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        let err = agent_interact(&json!({ "player": "Haaland", "action": "bogus" })).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        let err = agent_interact(&json!({ "player": "Haaland", "choices": "nope" })).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
    }
}
