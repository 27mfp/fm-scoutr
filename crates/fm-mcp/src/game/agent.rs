//! Agent pre-negotiation interactions (`#416`): list offered agent actions on a player's report,
//! preview availability/market-interest/contract-discussion/salvage-talks actions safely
//! (`apply: false`), and drive the resulting `QuickChatDynamicCard` (or
//! `PlayerAndAgentMeetingDynamicCard`) conversation while extracting structured agent info and
//! demand/interest lines in both English and Portuguese.

use serde_json::{Value, json};

use crate::game::career;
use crate::game::labels;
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

/// Terms present in `label_ids.rs` resolved through the game's string table (ADR 0013).
const CONTRACT_TERMS: [&str; 2] = ["contract", "contrato"];
const AVAILABLE_TERMS: [&str; 2] = ["available", "disponível"];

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
            '\u{2018}' | '\u{2019}' => '\'',
            other => other,
        })
        .collect()
}

fn contains_any_localized(folded: &str, seeds: &[&str], fallback_substrings: &[&str]) -> bool {
    if fallback_substrings.iter().any(|sub| folded.contains(sub)) {
        return true;
    }
    labels::localized(seeds)
        .iter()
        .map(|term| fold_pt(term))
        .any(|term| !term.is_empty() && folded.contains(term.as_str()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentAction {
    pub(crate) kind: &'static str,
    pub(crate) path: Vec<String>,
    pub(crate) enabled: bool,
}

/// Classify a player-report menu label into a canonical agent interaction kind.
///
/// Uses `labels::localized` (`label_ids.rs`, ADR 0013) for contract and availability terms
/// present in the game's string table, falling back to EN/PT stems for agent-specific strings not
/// yet captured in `label_ids.rs`.
pub(crate) fn classify_agent_action(folder: Option<&str>, label: &str) -> Option<&'static str> {
    let n = fold_pt(label);
    let folder_n = folder.map(fold_pt);
    let mentions_agent = n.contains("agent") || n.contains("agente");
    let mentions_contract = contains_any_localized(&n, &CONTRACT_TERMS, &["contract", "contrato"]);
    let in_contract_folder = folder_n
        .as_deref()
        .is_some_and(|f| contains_any_localized(f, &CONTRACT_TERMS, &["contract", "contrato"]));
    let mentions_availability =
        contains_any_localized(&n, &AVAILABLE_TERMS, &["availab", "disponib"]);

    if mentions_agent && mentions_availability {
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
        && mentions_contract
        && (n.contains("discuss")
            || n.contains("discutir")
            || n.contains("new ")
            || n.contains("novo "))
    {
        return Some("discuss_contract");
    }
    if (n.contains("salvage")
        || n.contains("retomar")
        || n.contains("reabrir")
        || n.contains("reconcil"))
        && (mentions_agent
            || in_contract_folder
            || mentions_contract
            || n.contains("talk")
            || n.contains("negocia"))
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

/// Extract the player subject named in an explicit agent-role line (EN or PT), already folded.
fn extract_role_player(folded_line: &str) -> Option<String> {
    if let Some(pos) = folded_line.find("'s agent") {
        let subject = folded_line[..pos].trim();
        if !subject.is_empty() {
            return Some(subject.to_string());
        }
    }
    if let Some(subject) = folded_line.strip_suffix("' agent") {
        let subject = subject.trim();
        if !subject.is_empty() {
            return Some(subject.to_string());
        }
    }
    for prefix in [
        "agente de ",
        "agente do ",
        "agente da ",
        "agente dos ",
        "agente das ",
    ] {
        if let Some(subject) = folded_line.strip_prefix(prefix) {
            let subject = subject.trim();
            if !subject.is_empty() {
                return Some(subject.to_string());
            }
        }
    }
    None
}

fn name_tokens(folded: &str) -> Vec<String> {
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether a card's player subject (`"haaland"`, `"erling haaland"`, `"prince cisse"`) is
/// compatible with the requested player name (`"Erling Haaland"`, `"P. Cissé"`, `"Haaland"`).
fn names_compatible(card_subject_folded: &str, requested_folded: &str) -> bool {
    let sub = name_tokens(card_subject_folded);
    let req = name_tokens(requested_folded);
    if sub.is_empty() || req.is_empty() {
        return false;
    }
    if sub == req {
        return true;
    }
    if sub.last() != req.last() {
        return (req.len() == 1 && sub.iter().any(|t| t == &req[0]))
            || (sub.len() == 1 && req.iter().any(|t| t == &sub[0]));
    }
    if sub.len() == 1 || req.len() == 1 {
        return true;
    }
    let (s0, r0) = (&sub[0], &req[0]);
    if s0 == r0 {
        return true;
    }
    if s0.chars().count() == 1 && r0.starts_with(s0.as_str()) {
        return true;
    }
    if r0.chars().count() == 1 && s0.starts_with(r0.as_str()) {
        return true;
    }
    false
}

/// Verify that an already-open `QuickChatDynamicCard` / `PlayerAndAgentMeetingDynamicCard` belongs
/// to `player`. Fails closed when an explicit agent-role line names a different player, or when
/// visible prompts do not mention the requested player's name/surname.
pub(crate) fn verify_open_card_matches_player(
    prompts: &[String],
    player: &str,
) -> Result<(), String> {
    let req_folded = fold_pt(player);
    let req_tokens = name_tokens(&req_folded);
    if req_tokens.is_empty() {
        return Ok(());
    }
    for line in prompts {
        let folded = fold_pt(line);
        if let Some(subject) = extract_role_player(&folded) {
            if names_compatible(&subject, &req_folded) {
                return Ok(());
            }
            return Err(format!(
                "open agent chat card is for {line:?}, not {player:?}"
            ));
        }
    }
    let surname = req_tokens
        .iter()
        .rev()
        .find(|t| t.chars().count() >= 2)
        .unwrap_or(&req_tokens[req_tokens.len() - 1]);
    let mentions_player = prompts
        .iter()
        .any(|line| name_tokens(&fold_pt(line)).iter().any(|t| t == surname));
    if mentions_player {
        Ok(())
    } else {
        Err(format!(
            "open agent chat card does not mention {player:?} in its visible prompts"
        ))
    }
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

        if agent_role.is_none() && extract_role_player(&n).is_some() {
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

fn open_agent_card_panel() -> Result<Option<String>, ToolError> {
    let panels = ui::open_panels()?;
    Ok(panels
        .into_iter()
        .find(|p| p == "QuickChatDynamicCard" || p == "PlayerAndAgentMeetingDynamicCard"))
}

fn collect_chat_prompts(chat: &Value, fallback: &[String]) -> (Vec<String>, Vec<String>) {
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
    if all_prompts.is_empty() {
        for p in fallback {
            if !all_prompts.iter().any(|s| s == p) {
                all_prompts.push(p.clone());
            }
        }
    }
    (all_prompts, final_prompts)
}

fn chat_next_step(chat: &Value) -> &'static str {
    if chat["open"].as_bool().unwrap_or(false) {
        "QuickChatDynamicCard is open; call game_agent_interact with apply: true and choices (0-based index or label substring) or close: true."
    } else if chat["concluded"].as_bool().unwrap_or(false) {
        "Agent interaction completed and closed."
    } else {
        "Agent chat closed without concluding; re-open with game_agent_interact if you still need to finish the conversation."
    }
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

    // If apply: true and an agent quick-chat / meeting card is already open, verify it belongs to
    // the requested player and re-read, step, or close it directly without falling through to
    // player_action while the modal card is covering the report.
    if apply
        && action != "list"
        && let Some(open_panel) = open_agent_card_panel()?
    {
        let current_prompts = career::read_meeting_prompts(&open_panel)?;
        if let Err(reason) = verify_open_card_matches_player(&current_prompts, player) {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                reason,
                "Close the currently open agent chat (call game_agent_interact with close: true for that player) before interacting with a different player.",
            )
            .with_details(json!({
                "panel": open_panel,
                "prompts": current_prompts,
            })));
        }
        let chat = career::meeting_interact(&choices, close)?;
        let (all_prompts, final_prompts) = collect_chat_prompts(&chat, &current_prompts);
        let summary = extract_agent_summary(&all_prompts);
        return Ok(json!({
            "fog_of_war_safe": true,
            "dry_run": false,
            "applied": true,
            "opened_chat": false,
            "continued_open_chat": true,
            "player": player,
            "action": action,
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
            "next_step": chat_next_step(&chat),
        }));
    }

    let menu = player_actions::player_action(&json!({ "player": player }))?;
    let shown_name = menu["player"].as_str().unwrap_or(player).to_string();
    let tree = menu["actions"].as_array().cloned().unwrap_or_default();
    let offered = collect_agent_actions(&tree);

    if action == "list" {
        return Ok(json!({
            "fog_of_war_safe": true,
            "dry_run": false,
            "applied": false,
            "player": shown_name,
            "action": "list",
            "count": offered.len(),
            "agent_actions": actions_json(&offered),
            "next_step": if offered.is_empty() {
                "No agent interactions are offered on this player's actions menu right now."
            } else {
                "Call game_agent_interact with one of the listed action kinds (apply: false to preview, or apply: true to open the agent chat)."
            },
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
    let mut open_now = open_agent_card_panel()?.is_some();
    if !open_now {
        for _ in 0..10 {
            ui::pause();
            if open_agent_card_panel()?.is_some() {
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
            "continued_open_chat": false,
            "player": shown_name,
            "action": action,
            "matched_path": matched.path,
            "action_result": trigger,
            "next_step": "The menu action ran without opening QuickChatDynamicCard; inspect action_result or game_state.",
        }));
    }

    let chat = career::meeting_interact(&choices, close)?;
    let (all_prompts, final_prompts) = collect_chat_prompts(&chat, &[]);
    let summary = extract_agent_summary(&all_prompts);

    Ok(json!({
        "fog_of_war_safe": true,
        "dry_run": false,
        "applied": true,
        "opened_chat": true,
        "continued_open_chat": false,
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
        "next_step": chat_next_step(&chat),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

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
    fn classifies_localized_contract_and_availability_via_string_table() {
        labels::testing::set(&[]);
        labels::testing::translate("contract", "Vertrag");
        labels::testing::translate("available", "Verfügbar");

        assert_eq!(
            classify_agent_action(Some("Vertrag"), "Agent: Discuss New Vertrag"),
            Some("discuss_contract")
        );
        assert_eq!(
            classify_agent_action(Some("Vertrag"), "Salvage"),
            Some("salvage_talks")
        );
        assert_eq!(
            classify_agent_action(None, "Ask Agent: Verfügbar?"),
            Some("availability")
        );

        labels::testing::set(&[]);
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
    fn extracts_en_pt_curly_apostrophe_and_short_agent_summary() {
        let en = vec![
            "Li Wei".to_string(),
            "Haaland\u{2019}s agent".to_string(),
            "Regional Agent".to_string(),
            "No relationship with you".to_string(),
            "€43.5K p/w".to_string(),
            "Agent could demand a comparatively high agent fee.".to_string(),
        ];
        let s_en = extract_agent_summary(&en);
        assert_eq!(s_en["agent_name"], "Li Wei");
        assert_eq!(s_en["agent_role"], "Haaland\u{2019}s agent");
        assert_eq!(s_en["influence"], "Regional Agent");
        assert_eq!(s_en["relationship"], "No relationship with you");
        assert_eq!(
            s_en["demand_lines"],
            json!([
                "€43.5K p/w",
                "Agent could demand a comparatively high agent fee."
            ])
        );

        let pt = vec![
            "Pini Zahavi".to_string(),
            "Agente de Haaland".to_string(),
            "Agente regional".to_string(),
            "Sem relação consigo".to_string(),
            "O agente é capaz de exigir uma comissão alta como parte do negócio.".to_string(),
        ];
        let s_pt = extract_agent_summary(&pt);
        assert_eq!(s_pt["agent_name"], "Pini Zahavi");
        assert_eq!(s_pt["agent_role"], "Agente de Haaland");
        assert_eq!(s_pt["influence"], "Agente regional");
        assert_eq!(s_pt["relationship"], "Sem relação consigo");
        assert_eq!(s_pt["demand_lines"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn verifies_open_card_matches_requested_player() {
        let haaland_prompts = vec![
            "Li Wei".to_string(),
            "Haaland\u{2019}s agent".to_string(),
            "€43.5K p/w".to_string(),
        ];
        assert!(verify_open_card_matches_player(&haaland_prompts, "Erling Haaland").is_ok());
        assert!(verify_open_card_matches_player(&haaland_prompts, "E. Haaland").is_ok());
        assert!(verify_open_card_matches_player(&haaland_prompts, "Nico Williams").is_err());

        let fernandes_prompts = vec![
            "Jorge Mendes".to_string(),
            "Matheus Fernandes's agent".to_string(),
        ];
        assert!(verify_open_card_matches_player(&fernandes_prompts, "Matheus Fernandes").is_ok());
        assert!(verify_open_card_matches_player(&fernandes_prompts, "Bruno Fernandes").is_err());

        let pt_prompt_only = vec!["Qual o interesse do seu clube em Nico Williams?".to_string()];
        assert!(verify_open_card_matches_player(&pt_prompt_only, "Nico Williams").is_ok());
        assert!(verify_open_card_matches_player(&pt_prompt_only, "Erling Haaland").is_err());
        assert!(verify_open_card_matches_player(&[], "Erling Haaland").is_err());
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

    // ---- ScriptedServer end-to-end tests (EN & PT) ----

    #[derive(Clone)]
    struct MenuFolder {
        label: String,
        enabled: bool,
        children: Vec<(String, bool)>,
    }

    #[derive(Clone)]
    struct ChatRound {
        prompts: Vec<String>,
        options: Vec<String>,
        /// If present, card shows `ExitButtonsVisible` with this label instead of options.
        exit_label: Option<String>,
        /// If true, card shows an SIButton directly named `close-button`.
        has_close_button: bool,
        /// If true, choosing an option immediately closes the card (Card::Closed).
        closes_on_pick: bool,
    }

    struct AgentFixture {
        player: String,
        menu: Vec<MenuFolder>,
        rounds: Vec<ChatRound>,
        card_open: bool,
        round_idx: usize,
        menu_open: bool,
        hovered_folder: Option<usize>,
    }

    fn el(
        path: &str,
        typ: &str,
        name: &str,
        text: &str,
        ancestors: &[&str],
        enabled: bool,
    ) -> Value {
        json!({
            "path": path,
            "type": typ,
            "name": name,
            "text": text,
            "shown": true,
            "enabled": enabled,
            "children": 0,
            "ancestors": ancestors,
            "classes": [],
        })
    }

    fn find_matching(elements: &[Value], req: &Value) -> Value {
        let name = req.get("name").and_then(Value::as_str);
        let typ = req.get("type").and_then(Value::as_str);
        let under = req.get("under").and_then(Value::as_str);
        let matches: Vec<Value> = elements
            .iter()
            .filter(|e| {
                let name_ok = name.is_none_or(|n| e["name"].as_str() == Some(n));
                let type_ok = typ.is_none_or(|t| e["type"].as_str() == Some(t));
                let under_ok = under.is_none_or(|u| {
                    e["path"]
                        .as_str()
                        .is_some_and(|p| p == u || p.starts_with(&format!("{u}/")))
                });
                name_ok && type_ok && under_ok
            })
            .cloned()
            .collect();
        json!({ "matches": matches })
    }

    fn build_elements(f: &AgentFixture) -> Vec<Value> {
        let mut out = vec![
            el(
                "1/0",
                "SIText",
                "PlayerName",
                &f.player,
                &["PlayerReport"],
                true,
            ),
            el(
                "1/1",
                "SIElement",
                "FrameActions",
                "",
                &["PlayerReport"],
                true,
            ),
            el(
                "1/1/0",
                "SIText",
                "text",
                "Actions",
                &["FrameActions", "PlayerReport"],
                true,
            ),
            el("1/2", "SIButton", "BackButton", "", &["PlayerReport"], true),
        ];

        if f.menu_open {
            let children_count = if f.hovered_folder.is_some() { 2 } else { 1 };
            out.push(json!({
                "path": "2",
                "type": "SIElement",
                "name": "FloatingElement",
                "text": "",
                "shown": true,
                "enabled": true,
                "children": children_count,
                "ancestors": [],
                "classes": [],
            }));
            for (i, item) in f.menu.iter().enumerate() {
                let entry_path = format!("2/0/{i}");
                let text_path = format!("2/0/{i}/0");
                out.push(el(
                    &entry_path,
                    "EntryElement",
                    "entry",
                    "",
                    &["FloatingElement"],
                    item.enabled,
                ));
                out.push(el(
                    &text_path,
                    "SIText",
                    "text",
                    &item.label,
                    &["EntryElement", "FloatingElement"],
                    item.enabled,
                ));
            }
            if let Some(folder_idx) = f.hovered_folder {
                for (j, (child_label, child_enabled)) in
                    f.menu[folder_idx].children.iter().enumerate()
                {
                    let entry_path = format!("2/1/{j}");
                    let text_path = format!("2/1/{j}/0");
                    out.push(el(
                        &entry_path,
                        "EntryElement",
                        "entry",
                        "",
                        &["FloatingElement"],
                        *child_enabled,
                    ));
                    out.push(el(
                        &text_path,
                        "SIText",
                        "text",
                        child_label,
                        &["EntryElement", "FloatingElement"],
                        *child_enabled,
                    ));
                }
            }
        }

        if f.card_open
            && let Some(round) = f.rounds.get(f.round_idx)
        {
            out.push(el("0", "SIElement", "QuickChatDynamicCard", "", &[], true));
            for (i, prompt) in round.prompts.iter().enumerate() {
                out.push(el(
                    &format!("0/2/{i}"),
                    "SIText",
                    "text",
                    prompt,
                    &["NPCBubbleFrame", "QuickChatDynamicCard"],
                    true,
                ));
            }
            if !round.options.is_empty() {
                out.push(el(
                    "0/4",
                    "SIElement",
                    "NewsResponseOptionalButtons",
                    "",
                    &["QuickChatDynamicCard"],
                    true,
                ));
                let opt_anchors = [
                    "StandardButton",
                    "SpeakToMeetingAnswerActionButton",
                    "NewsResponseOptionalButtons",
                    "QuickChatDynamicCard",
                ];
                for (i, opt) in round.options.iter().enumerate() {
                    out.push(el(
                        &format!("0/4/0/{i}/0"),
                        "SIText",
                        "text",
                        opt,
                        &opt_anchors,
                        true,
                    ));
                }
            }
            if let Some(exit_label) = &round.exit_label {
                out.push(el(
                    "0/7",
                    "SIElement",
                    "ExitButtonsVisible",
                    "",
                    &["QuickChatDynamicCard"],
                    true,
                ));
                out.push(el(
                    "0/7/0/0",
                    "SIText",
                    "text",
                    exit_label,
                    &[
                        "StandardButton",
                        "ExitButtonsVisible",
                        "QuickChatDynamicCard",
                    ],
                    true,
                ));
            }
            if round.has_close_button {
                out.push(el(
                    "0/9",
                    "SIButton",
                    "close-button",
                    "",
                    &["QuickChatDynamicCard"],
                    true,
                ));
            }
        }
        out
    }

    fn start_agent_server(mut f: AgentFixture) -> ScriptedServer {
        ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let op = req["op"].as_str().unwrap();
            let result = match op {
                "game_state" => {
                    let mut panels = vec!["PlayerReport"];
                    if f.card_open {
                        panels.push("QuickChatDynamicCard");
                    }
                    json!({
                        "phase": "in_game",
                        "flow_state": "CanContinue",
                        "is_processing": false,
                        "is_live_match": false,
                        "open_panels": panels,
                    })
                }
                "ui_find" => {
                    let els = build_elements(&f);
                    find_matching(&els, &req)
                }
                "ui_hover" => {
                    let path = req["path"].as_str().unwrap_or_default();
                    if let Some(rest) = path.strip_prefix("2/0/")
                        && let Ok(idx) = rest.parse::<usize>()
                        && !f.menu[idx].children.is_empty()
                    {
                        f.hovered_folder = Some(idx);
                    } else {
                        f.hovered_folder = None;
                    }
                    json!({ "hovered": true })
                }
                "ui_press" => {
                    let path = req["path"].as_str().unwrap_or_default();
                    if path == "1/1/0" {
                        f.menu_open = true;
                        f.hovered_folder = None;
                        json!({ "pressed": true })
                    } else if path == "1/2" {
                        f.menu_open = false;
                        f.hovered_folder = None;
                        json!({ "pressed": true })
                    } else if path.starts_with("2/0/") || path.starts_with("2/1/") {
                        f.menu_open = false;
                        f.hovered_folder = None;
                        f.card_open = true;
                        f.round_idx = 0;
                        json!({ "pressed": true, "via": "MenuEntry.HandleInteraction" })
                    } else if path == "0/7/0/0" || path == "0/9" {
                        f.card_open = false;
                        json!({ "pressed": true })
                    } else if path.starts_with("0/4/") {
                        let closes = f.rounds.get(f.round_idx).is_some_and(|r| r.closes_on_pick);
                        if closes {
                            f.card_open = false;
                        } else if f.round_idx + 1 < f.rounds.len() {
                            f.round_idx += 1;
                        } else {
                            f.card_open = false;
                        }
                        json!({ "pressed": true })
                    } else {
                        json!({ "pressed": true })
                    }
                }
                other => panic!("unexpected bridge op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        })
    }

    #[test]
    fn agent_interact_list_dry_run_and_missing_or_disabled_refusal_en() {
        let server = start_agent_server(AgentFixture {
            player: "Erling Haaland".into(),
            menu: vec![
                MenuFolder {
                    label: "Ask Agent About Availability".into(),
                    enabled: true,
                    children: vec![],
                },
                MenuFolder {
                    label: "Transfer".into(),
                    enabled: true,
                    children: vec![
                        ("Make an Offer".into(), true),
                        ("Ask Agent About Market Interest".into(), false),
                    ],
                },
            ],
            rounds: vec![],
            card_open: false,
            round_idx: 0,
            menu_open: false,
            hovered_folder: None,
        });
        let _env = BridgeEnv::set(server.addr());

        let listed = agent_interact(&json!({ "player": "Erling Haaland" })).unwrap();
        assert_eq!(listed["action"], json!("list"));
        assert_eq!(listed["dry_run"], json!(false));
        assert_eq!(listed["applied"], json!(false));
        assert_eq!(listed["count"], json!(2));
        assert!(listed["next_step"].as_str().is_some());

        let dry = agent_interact(&json!({
            "player": "Erling Haaland",
            "action": "availability",
            "apply": false,
        }))
        .unwrap();
        assert_eq!(dry["dry_run"], json!(true));
        assert_eq!(dry["applied"], json!(false));
        assert_eq!(dry["enabled"], json!(true));
        assert_eq!(dry["matched_path"], json!(["Ask Agent About Availability"]));
        assert!(dry["next_step"].as_str().is_some());

        let disabled = agent_interact(&json!({
            "player": "Erling Haaland",
            "action": "market_interest",
            "apply": false,
        }))
        .unwrap_err();
        assert_eq!(disabled.code, Code::PreconditionFailed);
        assert!(disabled.message.contains("disabled"));

        let missing = agent_interact(&json!({
            "player": "Erling Haaland",
            "action": "salvage_talks",
            "apply": false,
        }))
        .unwrap_err();
        assert_eq!(missing.code, Code::PreconditionFailed);
        assert!(missing.message.contains("not offered"));
    }

    #[test]
    fn agent_interact_open_step_substring_and_natural_conclusion_en() {
        let server = start_agent_server(AgentFixture {
            player: "Erling Haaland".into(),
            menu: vec![MenuFolder {
                label: "Ask Agent About Availability".into(),
                enabled: true,
                children: vec![],
            }],
            rounds: vec![
                ChatRound {
                    prompts: vec![
                        "Li Wei".into(),
                        "Haaland\u{2019}s agent".into(),
                        "Regional Agent".into(),
                        "No relationship with you".into(),
                        "€43.5K p/w".into(),
                    ],
                    options: vec![
                        "We\u{2019}re very keen to bring him in".into(),
                        "We\u{2019}re interested in signing him".into(),
                    ],
                    exit_label: None,
                    has_close_button: true,
                    closes_on_pick: false,
                },
                ChatRound {
                    prompts: vec![
                        "Li Wei".into(),
                        "Haaland\u{2019}s agent".into(),
                        "Agent could demand a comparatively high agent fee.".into(),
                    ],
                    options: vec!["Agree".into(), "Push back".into()],
                    exit_label: None,
                    has_close_button: true,
                    closes_on_pick: false,
                },
                ChatRound {
                    prompts: vec![
                        "Li Wei".into(),
                        "Haaland\u{2019}s agent".into(),
                        "He would expect a €120M transfer fee.".into(),
                    ],
                    options: vec![],
                    exit_label: Some("End Chat".into()),
                    has_close_button: true,
                    closes_on_pick: false,
                },
            ],
            card_open: false,
            round_idx: 0,
            menu_open: false,
            hovered_folder: None,
        });
        let _env = BridgeEnv::set(server.addr());

        let res = agent_interact(&json!({
            "player": "Erling Haaland",
            "action": "availability",
            "apply": true,
            "choices": ["very keen", "agree"],
        }))
        .unwrap();

        assert_eq!(res["dry_run"], json!(false));
        assert_eq!(res["applied"], json!(true));
        assert_eq!(res["opened_chat"], json!(true));
        assert_eq!(res["continued_open_chat"], json!(false));
        assert_eq!(res["open"], json!(false));
        assert_eq!(res["closed"], json!(true));
        assert_eq!(res["concluded"], json!(true));
        assert_eq!(res["ended_with"], json!("End Chat"));
        assert_eq!(res["rounds"], json!(2));
        assert!(res["next_step"].as_str().is_some());

        assert_eq!(res["agent_summary"]["agent_name"], json!("Li Wei"));
        assert_eq!(
            res["agent_summary"]["agent_role"],
            json!("Haaland\u{2019}s agent")
        );
        let demands: Vec<&str> = res["agent_summary"]["demand_lines"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(demands.contains(&"€43.5K p/w"), "demands={demands:?}");
        assert!(
            demands.contains(&"Agent could demand a comparatively high agent fee."),
            "demands={demands:?}"
        );
        assert!(
            demands.contains(&"He would expect a €120M transfer fee."),
            "demands={demands:?}"
        );
    }

    #[test]
    fn agent_interact_continued_open_chat_reread_wrong_player_ambiguity_and_early_close_pt() {
        let server = start_agent_server(AgentFixture {
            player: "Nico Williams".into(),
            menu: vec![MenuFolder {
                label: "Transferência".into(),
                enabled: true,
                children: vec![("Perguntar a agente sobre disponibilidade".into(), true)],
            }],
            rounds: vec![
                ChatRound {
                    prompts: vec![
                        "Félix Tainta".into(),
                        "Agente de Nico Williams".into(),
                        "Agente regional".into(),
                        "Sem relação consigo".into(),
                        "€43.5K p/w".into(),
                    ],
                    options: vec![
                        "Muito interessado".into(),
                        "Ligeiramente interessado".into(),
                    ],
                    exit_label: None,
                    has_close_button: true,
                    closes_on_pick: false,
                },
                ChatRound {
                    prompts: vec![
                        "Félix Tainta".into(),
                        "Agente de Nico Williams".into(),
                        "O agente é capaz de exigir uma comissão alta.".into(),
                    ],
                    options: vec!["Concordar".into(), "Contestar".into()],
                    exit_label: None,
                    has_close_button: true,
                    closes_on_pick: false,
                },
            ],
            card_open: false,
            round_idx: 0,
            menu_open: false,
            hovered_folder: None,
        });
        let _env = BridgeEnv::set(server.addr());

        let opened = agent_interact(&json!({
            "player": "Nico Williams",
            "action": "availability",
            "apply": true,
        }))
        .unwrap();
        assert_eq!(opened["opened_chat"], json!(true));
        assert_eq!(opened["open"], json!(true));
        assert_eq!(opened["closed"], json!(false));
        assert_eq!(opened["concluded"], json!(false));
        assert_eq!(opened["dry_run"], json!(false));
        assert!(opened["next_step"].as_str().is_some());

        let _ = server.requests();
        let reread = agent_interact(&json!({
            "player": "Nico Williams",
            "action": "availability",
            "apply": true,
        }))
        .unwrap();
        assert_eq!(reread["continued_open_chat"], json!(true));
        assert_eq!(reread["opened_chat"], json!(false));
        assert_eq!(reread["dry_run"], json!(false));
        assert_eq!(reread["open"], json!(true));
        assert_eq!(reread["rounds"], json!(0));
        assert!(reread["next_step"].as_str().is_some());
        let new_reqs = server.requests();
        assert!(
            !new_reqs
                .iter()
                .any(|r| r["op"] == json!("ui_press") && r["path"] == json!("1/1/0")),
            "must not fall through to player_action when card is open"
        );

        let wrong = agent_interact(&json!({
            "player": "Erling Haaland",
            "action": "availability",
            "apply": true,
            "choices": [0],
        }))
        .unwrap_err();
        assert_eq!(wrong.code, Code::PreconditionFailed);
        assert!(wrong.message.contains("Nico Williams"));

        let ambig = agent_interact(&json!({
            "player": "Nico Williams",
            "action": "availability",
            "apply": true,
            "choices": ["interessado"],
        }))
        .unwrap_err();
        assert_eq!(ambig.code, Code::InvalidArgument);
        assert!(
            ambig.message.contains("Muito interessado"),
            "{}",
            ambig.message
        );
        assert!(
            ambig.message.contains("Ligeiramente interessado"),
            "{}",
            ambig.message
        );

        let closed_early = agent_interact(&json!({
            "player": "Nico Williams",
            "action": "availability",
            "apply": true,
            "choices": ["muito"],
            "close": true,
        }))
        .unwrap();
        assert_eq!(closed_early["continued_open_chat"], json!(true));
        assert_eq!(closed_early["dry_run"], json!(false));
        assert_eq!(closed_early["closed"], json!(true));
        assert_eq!(closed_early["concluded"], json!(false));
        assert_eq!(closed_early["ended_with"], json!("close-button"));
        assert_eq!(closed_early["rounds"], json!(1));
        assert!(closed_early["next_step"].as_str().is_some());

        let demands: Vec<&str> = closed_early["agent_summary"]["demand_lines"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(demands.contains(&"€43.5K p/w"), "demands={demands:?}");
        assert!(
            demands.contains(&"O agente é capaz de exigir uma comissão alta."),
            "demands={demands:?}"
        );
    }

    #[test]
    fn agent_interact_continued_chat_keeps_transcript_summary_when_choice_closes_card() {
        let server = start_agent_server(AgentFixture {
            player: "Erling Haaland".into(),
            menu: vec![],
            rounds: vec![ChatRound {
                prompts: vec![
                    "Li Wei".into(),
                    "Haaland's agent".into(),
                    "€43.5K p/w".into(),
                ],
                options: vec!["Understood, thank you".into()],
                exit_label: None,
                has_close_button: true,
                closes_on_pick: true,
            }],
            card_open: true,
            round_idx: 0,
            menu_open: false,
            hovered_folder: None,
        });
        let _env = BridgeEnv::set(server.addr());

        let res = agent_interact(&json!({
            "player": "Erling Haaland",
            "action": "availability",
            "apply": true,
            "choices": ["understood"],
        }))
        .unwrap();

        assert_eq!(res["continued_open_chat"], json!(true));
        assert_eq!(res["dry_run"], json!(false));
        assert_eq!(res["closed"], json!(true));
        assert_eq!(res["concluded"], json!(true));
        assert_eq!(res["prompts"], json!([]));
        assert_eq!(res["agent_summary"]["agent_name"], json!("Li Wei"));
        assert_eq!(res["agent_summary"]["demand_lines"], json!(["€43.5K p/w"]));
        assert!(res["next_step"].as_str().is_some());
    }
}
