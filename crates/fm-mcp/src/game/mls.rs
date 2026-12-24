//! MLS roster rules: league-specific finances (salary cap, GAM/TAM, player slots), salary cap
//! buy-downs through GAM, draft allocations, draft-pick trade values and the waiver list.
//!
//! The read views open the game's own MLS panels (`FinancesLeagueSpecificCard`,
//! `DraftAllocationsCard`, `CompetitionEstimatedTradeValuesCard`, `CompetitionWaiverListTool`) and
//! parse their text; the buy-down opens the player's `Contract -> Adjust Salary Cap Impact`
//! action and drives the modal's `SISlider` with a dry-run preview unless `apply: true`.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::labels;
use crate::game::player_actions;
use crate::game::secondary_tabs;
use crate::game::ui::{
    Element, MODAL_TRIES, find, not_confirmed, panel_closes, panel_open, pause, plain, poll_for,
    press, shown, wait_for,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const CLUB_SCREEN: &str = "ClubScreen";
const RECRUITMENT: &str = "RecruitmentScreen";
const LEAGUE_SPECIFIC: &str = "FinancesLeagueSpecificCard";
const DRAFT_ALLOCATIONS: &str = "DraftAllocationsCard";
const TRADE_VALUES: &str = "CompetitionEstimatedTradeValuesCard";
const WAIVER_LIST: &str = "CompetitionWaiverListTool";
const CAP_DIALOG: &str = "ContractDetailsMLSWindow";
const CAP_ACTION: &str = "Adjust Salary Cap Impact";
const CAP_ACTION_LABELS: [&str; 2] = [
    "Adjust Salary Cap Impact",
    "Ajustar impacto do tecto salarial",
];
const TAB_TITLE: &str = "navigation-tab-title-text";
const SLIDER: &str = "SISlider";
const CONFIRM_BUTTON: &str = "button-primary-leading-icon-label";
const CANCEL_BUTTON: &str = "button-secondary-label";

/// The `game_mls_read` tool: read MLS league-specific finances, draft allocations, draft-pick
/// trade values or the waiver list.
pub fn read(arguments: &Value) -> ToolResult {
    let view = arguments
        .get("view")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("league_specific");
    match view {
        "league_specific" => read_league_specific(),
        "draft_allocations" => read_draft_allocations(),
        "trade_values" => read_trade_values(),
        "waiver_list" => read_waiver_list(),
        other => Err(ToolError::invalid(
            format!("unknown MLS view {other:?}"),
            "Pass view as \"league_specific\", \"draft_allocations\", \"trade_values\" or \"waiver_list\".",
        )),
    }
}

fn open_view(screen: &str, panel: &str, step: &str) -> Result<String, ToolError> {
    if !panel_open(panel)? && !secondary_tabs::open_by_event(screen, panel)? {
        return Err(not_confirmed(
            step,
            format!(
                "{panel} did not open from {screen}; the MLS panel may be unavailable in this save"
            ),
        ));
    }
    crate::game::ui::dismiss_tutorials()?;
    let root = wait_for(step, &format!("{panel} showing"), || {
        Ok(find(json!({ "name": panel, "limit": 3 }))?
            .into_iter()
            .find(|element| element.shown)
            .map(|element| element.path))
    })?;
    pause();
    Ok(root)
}

fn panel_texts(root: &str) -> Result<Vec<(Option<String>, String)>, ToolError> {
    Ok(
        shown(json!({ "type": "SIText", "under": root, "limit": 200 }))?
            .into_iter()
            .filter_map(|element| plain(&element).map(|text| (element.name, text)))
            .collect(),
    )
}

fn content_texts(root: &str) -> Result<Vec<String>, ToolError> {
    Ok(panel_texts(root)?
        .into_iter()
        .filter(|(name, _)| name.as_deref() != Some(TAB_TITLE))
        .map(|(_, text)| text)
        .collect())
}

fn read_league_specific() -> Result<Value, ToolError> {
    let root = open_view(CLUB_SCREEN, LEAGUE_SPECIFIC, "MLS league specifics")?;
    let tabs = shown(json!({ "name": TAB_TITLE, "under": root, "limit": 10 }))?;
    if tabs.is_empty() {
        return Err(not_confirmed(
            "MLS league specifics",
            "FinancesLeagueSpecificCard shows no Salary Cap / Transfer Budget / Player Slots tabs",
        ));
    }
    let mut sections: Vec<Vec<String>> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    for tab in tabs.iter().take(3) {
        let previous = content_texts(&root)?;
        press(tab)?;
        let changed = poll_for(12, || {
            let now = content_texts(&root)?;
            Ok((!now.is_empty() && now != previous).then_some(now))
        })?;
        sections.push(changed.unwrap_or(previous));
        labels.push(plain(tab).unwrap_or_default());
    }
    Ok(json!({
        "view": "league_specific",
        "tabs": labels,
        "salary_cap": sections.first().map(|s| parse_salary_cap(s)).unwrap_or(Value::Null),
        "transfer_budget": sections.get(1).map(|s| parse_transfer_budget(s)).unwrap_or(Value::Null),
        "player_slots": sections.get(2).map(|s| parse_player_slots(s)).unwrap_or(Value::Null),
    }))
}

fn read_draft_allocations() -> Result<Value, ToolError> {
    let root = open_view(RECRUITMENT, DRAFT_ALLOCATIONS, "MLS draft allocations")?;
    let texts = content_texts(&root)?;
    let mut view_value = parse_draft_allocations(&texts);
    if let Some(obj) = view_value.as_object_mut() {
        obj.insert("view".into(), json!("draft_allocations"));
    }
    Ok(view_value)
}

fn read_trade_values() -> Result<Value, ToolError> {
    let root = open_view(RECRUITMENT, TRADE_VALUES, "MLS draft trade values")?;
    let texts = content_texts(&root)?;
    Ok(parse_trade_values(&texts))
}

struct WaiverListSnapshot {
    value: Value,
    players_ready: bool,
    order_ready: bool,
}

impl WaiverListSnapshot {
    fn ready(&self) -> bool {
        self.players_ready && self.order_ready
    }
}

fn read_waiver_list_once(root: &str) -> Result<WaiverListSnapshot, ToolError> {
    let elements = shown(json!({ "type": "SIText", "under": root, "limit": 200 }))?;
    let texts: Vec<String> = elements.iter().filter_map(plain).collect();
    let count = elements
        .iter()
        .find(|element| element.name.as_deref() == Some("numbers-text"))
        .and_then(plain)
        .and_then(|text| text.trim().parse::<i64>().ok());
    let mut parsed = parse_waiver_list(&texts, count);
    let players = parse_waiver_players(&elements);
    let players_ready = count.is_some_and(|n| {
        if n == 0 {
            players.is_empty()
        } else {
            players.len() == n as usize
        }
    });
    let order_ready = parsed["pick_order"]
        .as_array()
        .is_some_and(|order| !order.is_empty());
    parsed["players"] = json!(players);
    Ok(WaiverListSnapshot {
        value: parsed,
        players_ready,
        order_ready,
    })
}

fn read_waiver_list_snapshot() -> Result<WaiverListSnapshot, ToolError> {
    let root = open_view(RECRUITMENT, WAIVER_LIST, "MLS waiver list")?;
    // The card renders its count before its virtualised rows and pick-order table; give the
    // table a few frames to bind so a non-empty list does not read as zero parsed rows.
    let mut last = WaiverListSnapshot {
        value: Value::Null,
        players_ready: false,
        order_ready: false,
    };
    let settled = poll_for(20, || {
        let snapshot = read_waiver_list_once(&root)?;
        let ready = snapshot.ready();
        if ready {
            return Ok(Some(snapshot));
        }
        last = snapshot;
        Ok(None)
    })?;
    Ok(settled.unwrap_or(last))
}

fn read_waiver_list() -> Result<Value, ToolError> {
    Ok(read_waiver_list_snapshot()?.value)
}

fn pairs(texts: &[String]) -> Vec<(String, String)> {
    let body = if texts.len() % 2 == 1 {
        &texts[1..]
    } else {
        texts
    };
    body.chunks_exact(2)
        .map(|pair| (pair[0].clone(), pair[1].clone()))
        .collect()
}

fn pair_value(pairs: &[(String, String)], index: usize) -> Option<String> {
    pairs.get(index).map(|(_, value)| value.clone())
}

fn pairs_json(pairs: &[(String, String)]) -> Vec<Value> {
    pairs
        .iter()
        .map(|(label, value)| json!({ "label": label, "value": value }))
        .collect()
}

fn parse_salary_cap(texts: &[String]) -> Value {
    let mut p = pairs(texts);
    p.truncate(5);
    json!({
        "cap_limit": pair_value(&p, 0),
        "spend": pair_value(&p, 1),
        "remaining_space": pair_value(&p, 2),
        "injured_contributions": pair_value(&p, 3),
        "waived_contributions": pair_value(&p, 4),
        "pairs": pairs_json(&p),
    })
}

fn parse_transfer_budget(texts: &[String]) -> Value {
    // The card's own layout is stable across clients: a heading, two transfer-fund pairs,
    // then the GAM heading and twelve pairs, then the TAM heading and four pairs.
    let body = if texts.first().is_some_and(|text| !text.starts_with('€')) {
        &texts[1..]
    } else {
        texts
    };
    let transfer = pairs(body.get(..body.len().min(4)).unwrap_or_default());
    let gam_slice = body.get(5..body.len().min(29)).unwrap_or_default();
    let tam_slice = body.get(30..body.len().min(38)).unwrap_or_default();
    let gam_pairs = pairs(gam_slice);
    let tam_pairs = pairs(tam_slice);
    json!({
        "transfer_funds": pair_value(&transfer, 0),
        "transfer_funds_season": pair_value(&transfer, 1),
        "gam": {
            "available_now": pair_value(&gam_pairs, 0),
            "previous_season": pair_value(&gam_pairs, 1),
            "expired_last_year": pair_value(&gam_pairs, 2),
            "remaining_last_year": pair_value(&gam_pairs, 3),
            "awarded_prize_money": pair_value(&gam_pairs, 4),
            "for_season": pair_value(&gam_pairs, 5),
            "current_season_change": pair_value(&gam_pairs, 6),
            "available_now_current": pair_value(&gam_pairs, 7),
            "available_at_season_start": pair_value(&gam_pairs, 8),
            "currently_available": pair_value(&gam_pairs, 9),
            "current_season": pair_value(&gam_pairs, 10),
            "current_season_at_start": pair_value(&gam_pairs, 11),
            "pairs": pairs_json(&gam_pairs),
        },
        "tam": {
            "available_now": pair_value(&tam_pairs, 0),
            "available_at_season_start": pair_value(&tam_pairs, 1),
            "awarded": pair_value(&tam_pairs, 2),
            "used": pair_value(&tam_pairs, 3),
            "pairs": pairs_json(&tam_pairs),
        },
    })
}

fn parse_int_or_text(text: &str) -> Value {
    text.trim()
        .parse::<i64>()
        .map(Value::from)
        .unwrap_or_else(|_| json!(text))
}

fn parse_player_slots(texts: &[String]) -> Value {
    let mut p = pairs(texts);
    p.truncate(9);
    let val = |index: usize| -> Value {
        pair_value(&p, index)
            .map(|text| parse_int_or_text(&text))
            .unwrap_or(Value::Null)
    };
    json!({
        "designated_player_slots": val(0),
        "designated_player_slots_available": val(1),
        "designated_players_contracted": val(2),
        "young_designated_players": val(3),
        "generation_adidas_players": val(4),
        "home_grown_players": val(5),
        "international_slots": val(6),
        "international_players": val(7),
        "u22_initiative_players": val(8),
        "pairs": pairs_json(&p),
    })
}

fn four_digit_year(text: &str) -> Option<i64> {
    let chars: Vec<char> = text.chars().collect();
    for window in chars.windows(4) {
        if window.iter().all(|c| c.is_ascii_digit()) {
            let digits: String = window.iter().collect();
            if let Ok(year) = digits.parse::<i64>() {
                if (1900..=2200).contains(&year) {
                    return Some(year);
                }
            }
        }
    }
    None
}

fn pick_round(text: &str) -> Option<i64> {
    let mut digits = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse::<i64>().ok()
}

fn parse_draft_allocations(texts: &[String]) -> Value {
    let mut groups: Vec<Value> = Vec::new();
    let mut current: Option<(i64, String, Vec<Value>)> = None;
    for text in texts {
        let trimmed = text.trim();
        if let Some(year) = four_digit_year(trimmed) {
            if let Some((year, label, picks)) = current.take() {
                groups.push(json!({ "year": year, "label": label, "picks": picks }));
            }
            current = Some((year, trimmed.to_string(), Vec::new()));
        } else if let Some(round) = pick_round(trimmed) {
            if let Some((_, _, picks)) = current.as_mut() {
                picks.push(json!({ "round": round, "label": trimmed }));
            }
        }
    }
    if let Some((year, label, picks)) = current.take() {
        groups.push(json!({ "year": year, "label": label, "picks": picks }));
    }
    json!({ "allocations": groups })
}

fn parse_trade_values(texts: &[String]) -> Value {
    let mut values: Vec<Value> = Vec::new();
    let mut start = None;
    for (index, text) in texts.iter().enumerate() {
        if four_digit_year(text).is_some() {
            start = Some(index);
            break;
        }
    }
    if let Some(start) = start {
        for row in texts[start..].chunks_exact(3) {
            let Some(year) = four_digit_year(&row[0]) else {
                continue;
            };
            values.push(json!({
                "year": year,
                "pick": row[1].trim(),
                "estimated_value": row[2].trim(),
            }));
        }
    }
    json!({ "view": "trade_values", "values": values })
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

fn parse_waiver_list(texts: &[String], players_found: Option<i64>) -> Value {
    // The pick order closes the card as alternating rank/team rows; read it from the end so
    // the parser does not depend on the English heading text.
    let mut reversed: Vec<(i64, String)> = Vec::new();
    let mut index = texts.len();
    while index >= 2 {
        let rank_text = texts[index - 2].trim();
        let team = texts[index - 1].trim();
        if is_number(rank_text) && !is_number(team) && !team.is_empty() {
            if let Ok(rank) = rank_text.parse::<i64>() {
                reversed.push((rank, team.to_string()));
                index -= 2;
                continue;
            }
        }
        break;
    }
    reversed.reverse();
    let pick_order: Vec<Value> = reversed
        .into_iter()
        .map(|(rank, team)| json!({ "rank": rank, "team": team }))
        .collect();
    json!({
        "view": "waiver_list",
        "players_found": players_found,
        "pick_order": pick_order,
        "players": [],
    })
}

fn parse_waiver_players(elements: &[Element]) -> Vec<Value> {
    let mut players: Vec<serde_json::Map<String, Value>> = Vec::new();
    for element in elements {
        if !element
            .ancestors
            .iter()
            .any(|ancestor| ancestor == "CompetitionWaiverListTool_PlayerSearch")
        {
            continue;
        }
        let name = element.name.as_deref().unwrap_or_default();
        let under = |wanted: &str| element.ancestors.iter().any(|ancestor| ancestor == wanted);
        let Some(text) = plain(element) else {
            continue;
        };
        if name == "primary-text" && under("PlayerNameButton") {
            let mut row = serde_json::Map::new();
            row.insert("name".into(), json!(text));
            row.insert("nation".into(), Value::Null);
            row.insert("club".into(), Value::Null);
            row.insert("division".into(), Value::Null);
            row.insert("position".into(), Value::Null);
            row.insert("role".into(), Value::Null);
            row.insert("age".into(), Value::Null);
            row.insert("contract".into(), Value::Null);
            row.insert("wage".into(), Value::Null);
            row.insert("recommendation".into(), Value::Null);
            row.insert("knowledge".into(), Value::Null);
            players.push(row);
            continue;
        }
        let Some(row) = players.last_mut() else {
            continue;
        };
        let set_if_empty = |row: &mut serde_json::Map<String, Value>, key: &str, value: Value| {
            if row.get(key).is_none_or(Value::is_null) {
                row.insert(key.into(), value);
            }
        };
        if name == "primary-text" && under("NationLink") {
            set_if_empty(row, "nation", json!(text));
        } else if name == "primary-text" && under("ClubLink") {
            set_if_empty(row, "club", json!(text));
        } else if name == "primary-text" && under("HasDivision") {
            set_if_empty(row, "division", json!(text));
        } else if name == "text" && under("data_display-cell-standard-small") {
            set_if_empty(row, "position", json!(text));
        } else if name == "grade-text" {
            set_if_empty(row, "recommendation", json!(text));
        } else if name == "scoutknowledge" {
            set_if_empty(row, "knowledge", json!(text));
        } else if name == "end-date-text" {
            set_if_empty(row, "contract", json!(text));
        } else if name == "text" && is_number(text.trim()) {
            set_if_empty(row, "age", parse_int_or_text(&text));
        } else if name == "text" && !text.contains('€') {
            set_if_empty(row, "role", json!(text));
        } else if name.is_empty() {
            if text.contains('€') {
                set_if_empty(row, "wage", json!(text));
            } else {
                set_if_empty(row, "contract", json!(text));
            }
        }
    }
    players.into_iter().map(Value::Object).collect()
}

fn euro_amount(text: &str) -> Option<i64> {
    crate::game::recruitment::parse_money(text)
}

fn cap_dialog_snapshot(root: &str) -> Result<Value, ToolError> {
    let elements = shown(json!({ "type": "SIText", "under": root, "limit": 100 }))?;
    Ok(parse_cap_dialog_elements(&elements))
}

/// Read the dialog from its elements: the minimum-cap-impact row is the one under
/// `SliderContent`, while the cap-impact and team rows sit above it, so the parser does not rely
/// on a label or amount starting the string (Portuguese puts the minimum label first).
fn parse_cap_dialog_elements(elements: &[Element]) -> Value {
    let mut per_week: Vec<i64> = Vec::new();
    let mut lump: Vec<i64> = Vec::new();
    let mut minimum = None;
    let mut confirmation = None;
    for element in elements.iter().filter(|element| element.shown) {
        let Some(text) = plain(element) else {
            continue;
        };
        let trimmed = text.trim();
        let euro_count = trimmed.matches('€').count();
        if euro_count == 0 {
            continue;
        }
        if euro_count > 1 || trimmed.ends_with('.') || trimmed.chars().count() > 80 {
            if confirmation.is_none() {
                confirmation = Some(trimmed.to_string());
            }
            continue;
        }
        let Some(amount) = euro_amount(trimmed) else {
            continue;
        };
        let lower = trimmed.to_lowercase();
        let is_per_week = lower.contains("p/w")
            || lower.contains("p/s")
            || lower.contains("per week")
            || lower.contains("por semana");
        if is_per_week && element.under("SliderContent") {
            if minimum.is_none() {
                minimum = Some(amount);
            }
        } else if is_per_week {
            per_week.push(amount);
        } else {
            lump.push(amount);
        }
    }
    let (minimum_cap, team_cap, team_spend, team_space) = if minimum.is_some() {
        (
            minimum,
            per_week.get(1).copied(),
            per_week.get(2).copied(),
            per_week.get(3).copied(),
        )
    } else {
        (
            per_week.get(1).copied(),
            per_week.get(2).copied(),
            per_week.get(3).copied(),
            per_week.get(4).copied(),
        )
    };
    json!({
        "cap_impact_pw": per_week.first().copied(),
        "minimum_cap_impact_pw": minimum_cap,
        "team_cap_pw": team_cap,
        "team_spend_pw": team_spend,
        "team_space_pw": team_space,
        "gam_available": lump.first().copied(),
        "confirmation": confirmation,
    })
}

fn find_action_in_tree(
    tree: &Value,
    wanted: &[&str],
    player: &str,
    action: &str,
) -> Result<Vec<String>, ToolError> {
    let mut offered: Vec<String> = Vec::new();
    for folder in tree["actions"].as_array().into_iter().flatten() {
        let folder_label = folder["action"].as_str().unwrap_or_default();
        for child in folder["children"].as_array().into_iter().flatten() {
            let label = child["action"].as_str().unwrap_or_default();
            offered.push(label.to_string());
            if labels::is_label(label, wanted) {
                return Ok(vec![folder_label.to_string(), label.to_string()]);
            }
        }
    }
    Err(ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        format!("{player}'s action menu has no {action:?} entry"),
        "Open game_player_action to see the menu the game offers for this player.",
    )
    .with_details(json!({ "offered": offered })))
}

fn find_cap_action(player: &str) -> Result<Vec<String>, ToolError> {
    let tree = player_actions::player_action(&json!({ "player": player }))?;
    find_action_in_tree(&tree, &CAP_ACTION_LABELS, player, CAP_ACTION)
}

const WAIVER_CLAIM_ACTION: &str = "Claim Player From Waivers";
const WAIVER_CLAIM_LABELS: [&str; 2] = [
    "Claim Player From Waivers",
    "Recrutar Jogadores dos Dispensados",
];

fn run_player_action(player: &str, path: &[String], confirm: bool) -> Result<Value, ToolError> {
    let arguments = json!({ "player": player, "path": path, "confirm": confirm });
    if confirm {
        return player_actions::player_action(&arguments);
    }
    let mut last = None;
    for attempt in 0..3 {
        match player_actions::player_action(&arguments) {
            Ok(value) => return Ok(value),
            Err(error) => {
                last = Some(error);
                if attempt < 2 {
                    let _ = player_actions::player_action(&json!({ "player": player }));
                    pause();
                    pause();
                }
            }
        }
    }
    Err(last.expect("loop records an error"))
}

fn read_player_actions(player: &str) -> Result<Value, ToolError> {
    let mut last = None;
    for attempt in 0..3 {
        match player_actions::player_action(&json!({ "player": player })) {
            Ok(value) => return Ok(value),
            Err(error) => {
                last = Some(error);
                if attempt < 2 {
                    pause();
                    pause();
                }
            }
        }
    }
    Err(last.expect("loop records an error"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WaiverClaimOutcome {
    Removed,
    StillListed,
    Unsettled,
}

/// Read the claimed player from a settled waiver-list snapshot. Only a complete rendered list
/// (every counted row parsed) that omits him counts as removal; a partially bound virtualised
/// table stays unsettled.
fn waiver_claim_outcome(list: &Value, player: &str) -> WaiverClaimOutcome {
    let players = list["players"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    if players.iter().any(|row| {
        row["name"]
            .as_str()
            .is_some_and(|name| crate::game::recruitment::same_player(name, player))
    }) {
        return WaiverClaimOutcome::StillListed;
    }
    let Some(count) = list["players_found"].as_i64() else {
        return WaiverClaimOutcome::Unsettled;
    };
    if count == 0 && players.is_empty() {
        return WaiverClaimOutcome::Removed;
    }
    if count > 0 && players.len() == count as usize {
        return WaiverClaimOutcome::Removed;
    }
    WaiverClaimOutcome::Unsettled
}

/// The `game_mls_waiver_claim` tool: open a player on `CompetitionWaiverListTool`, run the
/// player's `Transfer -> Claim Player From Waivers` action (preview by default), and read the
/// waiver list back after applying.
pub fn waiver_claim(arguments: &Value) -> ToolResult {
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player is required",
                "Pass the waiver-list player's name as the game shows it, for example \"Jonathan Sirois\".",
            )
        })?;
    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let root = open_view(RECRUITMENT, WAIVER_LIST, "MLS waiver claim")?;
    let elements = shown(json!({ "type": "SIText", "under": root, "limit": 200 }))?;
    let mut available: Vec<String> = Vec::new();
    let mut link = None;
    for element in &elements {
        if element.name.as_deref() != Some("primary-text")
            || !element
                .ancestors
                .iter()
                .any(|ancestor| ancestor == "PlayerNameButton")
        {
            continue;
        }
        let Some(name) = plain(element) else {
            continue;
        };
        available.push(name.clone());
        if crate::game::recruitment::same_player(&name, player) {
            link = Some(element.clone());
            break;
        }
    }
    let link = link.ok_or_else(|| {
        ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!("no waiver-list player matches {player:?}"),
            "Call game_mls_read view \"waiver_list\" to see the players currently on the list.",
        )
        .with_details(json!({ "players": available }))
    })?;
    bridge::ui_pointer_required(&link.path, None, "click", None, None, false)?;
    pause();
    pause();
    wait_for("MLS waiver claim", "the player report opening", || {
        Ok(panel_open("PlayerReport")?.then_some(()))
    })?;
    pause();
    let tree = read_player_actions(player)?;
    let shown_name = tree["player"].as_str().unwrap_or(player).to_string();
    let path = find_action_in_tree(
        &tree,
        &WAIVER_CLAIM_LABELS,
        &shown_name,
        WAIVER_CLAIM_ACTION,
    )?;
    if !apply {
        let preview = run_player_action(&shown_name, &path, false)?;
        return Ok(json!({
            "player": shown_name,
            "path": path,
            "offered": true,
            "ran": false,
            "dry_run": true,
            "preview": preview,
            "note": "Dry run: the claim is offered and enabled. Call again with apply: true to claim the player.",
        }));
    }
    pause();
    let result = run_player_action(&shown_name, &path, true)?;
    if result["ran"] != json!(true) {
        return Err(not_confirmed(
            "MLS waiver claim",
            "the Claim Player From Waivers action did not run",
        ));
    }
    // Let the game finish the claim before reading the list back.
    for _ in 0..60 {
        pause();
        let state = bridge::game_state()?;
        if !state["is_processing"].as_bool().unwrap_or(false) {
            break;
        }
    }
    let after = read_waiver_list_snapshot();
    let (waiver_after, waiver_error, outcome) = match after {
        Ok(snapshot) => {
            let outcome = if snapshot.players_ready {
                waiver_claim_outcome(&snapshot.value, &shown_name)
            } else {
                WaiverClaimOutcome::Unsettled
            };
            (Some(snapshot.value), None, outcome)
        }
        Err(error) => (None, Some(error.message), WaiverClaimOutcome::Unsettled),
    };
    let verified = outcome == WaiverClaimOutcome::Removed;
    let note = if verified {
        "The player is no longer on the waiver list after the claim.".to_string()
    } else if let Some(error) = waiver_error.as_deref() {
        format!(
            "The claim action ran and its confirmation was answered, but the waiver list re-read failed: {error}"
        )
    } else if outcome == WaiverClaimOutcome::StillListed {
        format!(
            "The claim action ran and its confirmation was answered, but {shown_name} is still on the waiver list; the claim may be pending or was not applied."
        )
    } else {
        "The claim action ran and its confirmation was answered; the waiver list re-read was not yet settled, so re-read it to see when the player leaves it.".to_string()
    };
    Ok(json!({
        "player": shown_name,
        "path": path,
        "ran": true,
        "dialog_title": result["dialog_title"],
        "dialog_message": result["dialog_message"],
        "dialog_confirmed": result["dialog_confirmed"],
        "verified": verified,
        "waiver_after": waiver_after,
        "waiver_error": waiver_error,
        "note": note,
    }))
}

fn open_cap_dialog(player: &str, path: &[String]) -> Result<String, ToolError> {
    player_actions::player_action(&json!({
        "player": player,
        "path": path,
        "confirm": true,
    }))?;
    if !panel_open(CAP_DIALOG)? {
        wait_for(
            "MLS salary cap adjustment",
            "ContractDetailsMLSWindow opening",
            || Ok(panel_open(CAP_DIALOG)?.then_some(())),
        )?;
    }
    let root = wait_for(
        "MLS salary cap adjustment",
        "ContractDetailsMLSWindow showing",
        || {
            Ok(find(json!({ "name": CAP_DIALOG, "limit": 3 }))?
                .into_iter()
                .find(|element| element.shown)
                .map(|element| element.path))
        },
    )?;
    pause();
    Ok(root)
}

fn dialog_button(
    root: &str,
    name: &str,
    class_fragment: &str,
) -> Result<Option<Element>, ToolError> {
    let buttons = shown(json!({ "type": "SIButton", "under": root, "limit": 40 }))?;
    if let Some(button) = buttons
        .iter()
        .find(|button| button.name.as_deref() == Some(name))
    {
        return Ok(Some(button.clone()));
    }
    Ok(buttons
        .iter()
        .find(|button| {
            button
                .classes
                .iter()
                .any(|class| class.contains(class_fragment))
        })
        .cloned())
}

fn restore_cap_slider(
    path: &str,
    root: &str,
    before: &Value,
    original_step: &mut Option<i64>,
    max_step: Option<i64>,
) -> bool {
    let matches_before = |snapshot: &Value| {
        snapshot["cap_impact_pw"] == before["cap_impact_pw"]
            && snapshot["gam_available"] == before["gam_available"]
    };
    if let Some(original) = *original_step
        && bridge::ui_set_value(path, json!(original as f64)).is_ok()
    {
        pause();
        if let Ok(back) = cap_dialog_snapshot(root)
            && matches_before(&back)
        {
            return true;
        }
    }
    if let Some(max) = max_step {
        for step in 0..=max {
            if bridge::ui_set_value(path, json!(step as f64)).is_err() {
                continue;
            }
            pause();
            if let Ok(snapshot) = cap_dialog_snapshot(root)
                && matches_before(&snapshot)
            {
                *original_step = Some(step);
                return true;
            }
        }
    }
    false
}

fn close_cap_dialog(root: &str) -> Result<bool, ToolError> {
    if let Some(cancel) = dialog_button(root, CANCEL_BUTTON, "buttons-button-secondary-default")? {
        press(&cancel)?;
        if panel_closes(CAP_DIALOG, MODAL_TRIES)? {
            return Ok(true);
        }
    }
    Ok(!panel_open(CAP_DIALOG)?)
}

/// The `game_mls_salary_cap_adjust` tool: read or buy down a player's MLS salary-cap impact with
/// GAM. Dry-run by default (the slider is previewed and the dialog cancelled); `apply: true`
/// confirms the dialog and reopens it to verify the new cap impact and GAM balance.
pub fn salary_cap_adjust(arguments: &Value) -> ToolResult {
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player is required",
                "Pass the player's name as the game shows it, for example \"Duncan McGuire\".",
            )
        })?;
    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let target_pw = arguments.get("cap_impact_pw").and_then(Value::as_i64);
    let target_step = arguments.get("step").and_then(Value::as_i64);
    if target_pw.is_some() && target_step.is_some() {
        return Err(ToolError::invalid(
            "pass either cap_impact_pw or step, not both",
            "Use cap_impact_pw (euros per week) to choose the slider step whose preview shows that cap impact, or step for the raw slider index.",
        ));
    }
    if target_pw.is_some_and(|value| value < 0) {
        return Err(ToolError::invalid(
            "cap_impact_pw must be non-negative",
            "Pass the target weekly cap impact in euros, for example 2500.",
        ));
    }
    if target_step.is_some_and(|value| value < 0) {
        return Err(ToolError::invalid(
            "step must be non-negative",
            "Pass a slider step from 0 to the maximum step the dialog reports.",
        ));
    }
    if apply && target_pw.is_none() && target_step.is_none() {
        return Err(ToolError::invalid(
            "apply: true needs cap_impact_pw or step",
            "Pass the target weekly cap impact in euros, or omit apply to read the dialog only.",
        ));
    }

    bridge::open_tab(Some("PortalScreen"))?;
    wait_for("MLS salary cap adjustment", "PortalScreen showing", || {
        Ok(panel_open("PortalScreen")?.then_some(()))
    })?;
    pause();
    let path = find_cap_action(player)?;
    let root = open_cap_dialog(player, &path)?;
    let mut before = cap_dialog_snapshot(&root)?;
    if let Some(object) = before.as_object_mut() {
        object.insert("confirmation".into(), Value::Null);
    }
    let slider = match find(json!({ "type": SLIDER, "under": root, "limit": 3 }))?
        .into_iter()
        .find(|element| element.shown)
    {
        Some(slider) => slider,
        None => {
            let _ = close_cap_dialog(&root);
            return Err(not_confirmed(
                "MLS salary cap adjustment",
                "the cap-impact dialog has no SISlider",
            ));
        }
    };

    let mut original_step: Option<i64> = None;
    let mut max_step: Option<i64> = None;
    let outcome: Result<Value, ToolError> = (|| {
        let mut steps: Vec<Value> = Vec::new();
        let mut preview = before.clone();
        if target_pw.is_some() || target_step.is_some() {
            let _ = bridge::ui_set_value(&slider.path, json!(0.0))?;
            pause();
            let high = bridge::ui_set_value(&slider.path, json!(1_000_000.0))?;
            let max = high["value"].as_f64().unwrap_or(0.0).round() as i64;
            max_step = Some(max);
            pause();

            let mut chosen: Option<i64> = target_step;
            for step in 0..=max {
                bridge::ui_set_value(&slider.path, json!(step as f64))?;
                pause();
                let snapshot = cap_dialog_snapshot(&root)?;
                steps.push(json!({
                    "step": step,
                    "cap_impact_pw": snapshot["cap_impact_pw"],
                    "gam_available": snapshot["gam_available"],
                }));
                if original_step.is_none() && snapshot["cap_impact_pw"] == before["cap_impact_pw"] {
                    original_step = Some(step);
                }
                if target_pw.is_some() && snapshot["cap_impact_pw"].as_i64() == target_pw {
                    chosen = Some(step);
                }
            }
            if let Some(step) = target_step
                && step > max
            {
                return Err(ToolError::invalid(
                    format!("step {step} is outside the slider range 0..={max}"),
                    "Pass a step within the range reported by the dialog.",
                ));
            }
            let Some(step) = chosen else {
                return Err(ToolError::invalid(
                    format!(
                        "no slider step shows cap_impact_pw {} for {player}",
                        target_pw.unwrap_or_default()
                    ),
                    "Choose one of the cap_impact_pw values in details.steps.",
                )
                .with_details(json!({ "before": before, "steps": steps })));
            };
            let set = bridge::ui_set_value(&slider.path, json!(step as f64))?;
            pause();
            preview = cap_dialog_snapshot(&root)?;
            if set["value"].as_f64().map(f64::round).unwrap_or(-1.0) as i64 != step {
                return Err(not_confirmed(
                    "MLS salary cap adjustment",
                    format!("the slider did not stay at step {step}"),
                ));
            }
        }

        let changed = preview["cap_impact_pw"] != before["cap_impact_pw"]
            || preview["gam_available"] != before["gam_available"];

        if !apply {
            let restored = if target_pw.is_some() || target_step.is_some() {
                restore_cap_slider(&slider.path, &root, &before, &mut original_step, max_step)
            } else {
                false
            };
            if (target_pw.is_some() || target_step.is_some()) && !restored {
                return Err(not_confirmed(
                    "MLS salary cap adjustment",
                    "the dry run could not restore the original slider step",
                ));
            }
            let closed = close_cap_dialog(&root)?;
            if !closed {
                return Err(not_confirmed(
                    "MLS salary cap adjustment",
                    "the dialog did not close after the dry run",
                ));
            }
            return Ok(json!({
                "player": player,
                "applied": false,
                "changed": changed,
                "restored": restored,
                "dialog_closed": closed,
                "before": before,
                "preview": preview,
                "steps": steps,
                "note": "Dry run: the slider was previewed, restored to its original step and the dialog cancelled, so nothing was confirmed. Call again with apply: true to buy down the cap impact.",
            }));
        }

        if !changed {
            return Err(ToolError::invalid(
                "the requested slider step does not change the cap impact or GAM balance",
                "Pass a different cap_impact_pw or step from details.steps.",
            )
            .with_details(json!({ "before": before, "preview": preview, "steps": steps })));
        }

        let confirm = dialog_button(&root, CONFIRM_BUTTON, "buttons-button-primary-default")?
            .ok_or_else(|| {
                not_confirmed(
                    "MLS salary cap adjustment",
                    "the dialog has no Confirm button",
                )
            })?;
        press(&confirm)?;
        if !panel_closes(CAP_DIALOG, MODAL_TRIES)? {
            return Err(not_confirmed(
                "MLS salary cap adjustment",
                "the cap-impact dialog stayed open after Confirm",
            ));
        }

        let reopened = open_cap_dialog(player, &path)?;
        let after = cap_dialog_snapshot(&reopened)?;
        let closed = close_cap_dialog(&reopened)?;
        let verified = after["cap_impact_pw"] == preview["cap_impact_pw"]
            && after["gam_available"] == preview["gam_available"];
        if !verified || !closed {
            return Err(not_confirmed(
                "MLS salary cap adjustment",
                format!(
                    "the dialog confirmed but the reopened read-back did not verify: expected cap impact {:?} and GAM {:?}, read {:?} and {:?}, closed: {closed}",
                    preview["cap_impact_pw"],
                    preview["gam_available"],
                    after["cap_impact_pw"],
                    after["gam_available"]
                ),
            )
            .with_details(json!({
                "before": before,
                "preview": preview,
                "after": after,
                "steps": steps,
            })));
        }

        Ok(json!({
            "player": player,
            "applied": true,
            "changed": true,
            "verified": verified,
            "dialog_closed": closed,
            "before": before,
            "preview": preview,
            "after": after,
            "steps": steps,
            "note": "The cap impact was bought down with GAM and read back from a reopened dialog.",
        }))
    })();

    match outcome {
        Ok(value) => Ok(value),
        Err(error) => {
            restore_cap_slider(&slider.path, &root, &before, &mut original_step, max_step);
            let _ = close_cap_dialog(&root);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn league_specific_parsers_read_cap_gam_tam_and_slots() {
        let salary_cap = strings(&[
            "Salary Cap",
            "League Salary Cap",
            "€105K p/w",
            "League Salary Cap",
            "€60K / €105K per week",
            "Remaining Salary Cap Space",
            "€47K p/w",
            "Salary contributions of injured players that can't be waived",
            "€60 p/w",
            "Salary contributions of waived players that still count towards the cap",
            "N/A",
        ]);
        let cap = parse_salary_cap(&salary_cap);
        assert_eq!(cap["cap_limit"], json!("€105K p/w"));
        assert_eq!(cap["spend"], json!("€60K / €105K per week"));
        assert_eq!(cap["remaining_space"], json!("€47K p/w"));
        assert_eq!(cap["injured_contributions"], json!("€60 p/w"));
        assert_eq!(cap["waived_contributions"], json!("N/A"));

        let transfer = strings(&[
            "Transfer Funds",
            "Remaining Transfer funds",
            "€1M / €1M",
            "Team Transfer funds for season",
            "€1.03M",
            "General Allocation Money",
            "Available now",
            "€1.09M",
            "2025 GAM",
            "€0",
            "Expired GAM from last year",
            "€0",
            "Remaining GAM from last year",
            "€1.09M",
            "General Allocation money awarded as prize money this season",
            "€0",
            "General Allocation money for season",
            "€1.09M",
            "GAM change in/out in 2026",
            "€0",
            "Available now",
            "€1.09M",
            "Available at season start",
            "€1.09M",
            "General Allocation money currently available",
            "€1.09M",
            "2026 GAM",
            "€2.83M",
            "Available at season start",
            "€1.59M",
            "Targeted Allocation Money",
            "Available now",
            "€1.2M",
            "Available at season start",
            "€1.83M",
            "Awarded",
            "€0",
            "Used",
            "€629K",
            "Transfer",
            "Available",
            "€1.03M",
        ]);
        let budget = parse_transfer_budget(&transfer);
        assert_eq!(budget["transfer_funds"], json!("€1M / €1M"));
        assert_eq!(budget["transfer_funds_season"], json!("€1.03M"));
        assert_eq!(budget["gam"]["available_now"], json!("€1.09M"));
        assert_eq!(budget["gam"]["previous_season"], json!("€0"));
        assert_eq!(budget["gam"]["current_season"], json!("€2.83M"));
        assert_eq!(budget["gam"]["current_season_at_start"], json!("€1.59M"));
        assert_eq!(budget["tam"]["available_now"], json!("€1.2M"));
        assert_eq!(budget["tam"]["available_at_season_start"], json!("€1.83M"));
        assert_eq!(budget["tam"]["awarded"], json!("€0"));
        assert_eq!(budget["tam"]["used"], json!("€629K"));

        let slots = strings(&[
            "Player Slots",
            "Number of club Designated Player slots",
            "2",
            "Number of club Designated Player slots available",
            "0",
            "Number of Designated Players contracted by the club",
            "2",
            "Number of Young Designated Players contracted by the club",
            "0",
            "Number of Generation Adidas players",
            "0",
            "Number of home grown players",
            "5",
            "Number of International slots",
            "8",
            "Number of International players at club",
            "9",
            "Number of U22 Initiative players at club",
            "2",
        ]);
        let slots = parse_player_slots(&slots);
        assert_eq!(slots["designated_player_slots"], json!(2));
        assert_eq!(slots["designated_player_slots_available"], json!(0));
        assert_eq!(slots["designated_players_contracted"], json!(2));
        assert_eq!(slots["international_slots"], json!(8));
        assert_eq!(slots["international_players"], json!(9));
        assert_eq!(slots["u22_initiative_players"], json!(2));
    }

    #[test]
    fn draft_allocations_and_trade_values_parse_their_tables() {
        let allocations = strings(&[
            "MLS 2028 Superdraft",
            "1st round pick",
            "2nd round pick",
            "3rd round pick",
            "MLS 2029 Superdraft",
            "1st round pick",
            "2nd round pick",
            "3rd round pick",
            "MLS 2030 Superdraft",
            "1st round pick",
            "2nd round pick",
            "3rd round pick",
            "Offer To MLS clubs",
        ]);
        let parsed = parse_draft_allocations(&allocations);
        let groups = parsed["allocations"].as_array().unwrap();
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0]["year"], json!(2028));
        assert_eq!(groups[0]["picks"].as_array().unwrap().len(), 3);
        assert_eq!(groups[0]["picks"][0]["round"], json!(1));
        assert_eq!(groups[2]["year"], json!(2030));

        let trade_values = strings(&[
            "Estimated Value",
            "Draft Pick",
            "Year",
            "2026",
            "1st Round Superdraft 2026",
            "€670K - €1M",
            "2026",
            "2nd Round Superdraft 2026",
            "€167K - €251K",
            "2027",
            "1st Round Superdraft 2027",
            "€502K - €754K",
        ]);
        let parsed = parse_trade_values(&trade_values);
        let values = parsed["values"].as_array().unwrap();
        assert_eq!(values.len(), 3);
        assert_eq!(values[0]["year"], json!(2026));
        assert_eq!(values[0]["pick"], json!("1st Round Superdraft 2026"));
        assert_eq!(values[0]["estimated_value"], json!("€670K - €1M"));
        assert_eq!(values[2]["year"], json!(2027));
    }

    #[test]
    fn waiver_list_parser_reads_count_and_pick_order() {
        let texts = strings(&[
            "Filters",
            "Clear",
            "0",
            "Players Found",
            "Scouted players only",
            "Waiver List Pick Order",
            "Team",
            "#",
            "1",
            "San Diego FC",
            "2",
            "St. Louis CITY",
            "16",
            "Houston",
            "21",
            "Real Salt Lake",
        ]);
        let parsed = parse_waiver_list(&texts, Some(0));
        assert_eq!(parsed["players_found"], json!(0));
        let order = parsed["pick_order"].as_array().unwrap();
        assert_eq!(order.len(), 4);
        assert_eq!(order[0]["rank"], json!(1));
        assert_eq!(order[0]["team"], json!("San Diego FC"));
        assert_eq!(order[2]["team"], json!("Houston"));
        assert_eq!(order[3]["rank"], json!(21));
    }

    #[test]
    fn waiver_players_parser_reads_rows_by_cell_structure() {
        let mk = |name: Option<&str>, text: &str, ancestors: &[&str]| -> Element {
            Element::parse(&json!({
                "path": "0/7/0/row",
                "name": name,
                "type": "SIText",
                "text": text,
                "shown": true,
                "enabled": true,
                "ancestors": ancestors,
            }))
        };
        let elements = vec![
            mk(
                Some("primary-text"),
                "Jonathan Sirois",
                &["PlayerNameButton", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("primary-text"),
                "Canada",
                &["NationLink", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("primary-text"),
                "FC Dallas",
                &["ClubLink", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("primary-text"),
                "MLS",
                &["HasDivision", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("text"),
                "GK",
                &[
                    "data_display-cell-standard-small",
                    "CompetitionWaiverListTool_PlayerSearch",
                ],
            ),
            mk(
                Some("text"),
                "Goalkeeper",
                &["frame", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("text"),
                "25",
                &["View", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                None,
                "Unknown",
                &["View", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                None,
                "€4.2K - €5.75K p/w",
                &["View", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("grade-text"),
                "-",
                &["NoGrade", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("scoutknowledge"),
                "None",
                &["View", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("primary-text"),
                "Francesco Montali",
                &["PlayerNameButton", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("primary-text"),
                "U.S.A.",
                &["NationLink", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("primary-text"),
                "San Jose",
                &["ClubLink", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("primary-text"),
                "MLS",
                &["HasDivision", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("text"),
                "GK",
                &[
                    "data_display-cell-standard-small",
                    "CompetitionWaiverListTool_PlayerSearch",
                ],
            ),
            mk(
                Some("text"),
                "No-nonsense goalkeeper",
                &["frame", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("text"),
                "25",
                &["View", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                None,
                "Unknown",
                &["View", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                None,
                "€1.3K - €2K p/w",
                &["View", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("grade-text"),
                "-",
                &["NoGrade", "CompetitionWaiverListTool_PlayerSearch"],
            ),
            mk(
                Some("scoutknowledge"),
                "None",
                &["View", "CompetitionWaiverListTool_PlayerSearch"],
            ),
        ];
        let players = parse_waiver_players(&elements);
        assert_eq!(players.len(), 2);
        assert_eq!(players[0]["name"], json!("Jonathan Sirois"));
        assert_eq!(players[0]["nation"], json!("Canada"));
        assert_eq!(players[0]["club"], json!("FC Dallas"));
        assert_eq!(players[0]["division"], json!("MLS"));
        assert_eq!(players[0]["position"], json!("GK"));
        assert_eq!(players[0]["role"], json!("Goalkeeper"));
        assert_eq!(players[0]["age"], json!(25));
        assert_eq!(players[0]["contract"], json!("Unknown"));
        assert_eq!(players[0]["wage"], json!("€4.2K - €5.75K p/w"));
        assert_eq!(players[0]["recommendation"], json!("-"));
        assert_eq!(players[0]["knowledge"], json!("None"));
        assert_eq!(players[1]["name"], json!("Francesco Montali"));
        assert_eq!(players[1]["club"], json!("San Jose"));
    }

    #[test]
    fn waiver_claim_outcome_needs_a_complete_list_without_the_player() {
        assert_eq!(
            waiver_claim_outcome(
                &json!({ "players_found": 0, "players": [] }),
                "Jonathan Sirois"
            ),
            WaiverClaimOutcome::Removed
        );
        assert_eq!(
            waiver_claim_outcome(
                &json!({ "players_found": 1, "players": [{ "name": "Francesco Montali" }] }),
                "Jonathan Sirois"
            ),
            WaiverClaimOutcome::Removed
        );
        assert_eq!(
            waiver_claim_outcome(
                &json!({ "players_found": 2, "players": [{ "name": "Francesco Montali" }] }),
                "Jonathan Sirois"
            ),
            WaiverClaimOutcome::Unsettled
        );
        assert_eq!(
            waiver_claim_outcome(
                &json!({ "players_found": 1, "players": [
                    { "name": "Francesco Montali" },
                    { "name": "Evan Louro" }
                ] }),
                "Jonathan Sirois"
            ),
            WaiverClaimOutcome::Unsettled
        );
        assert_eq!(
            waiver_claim_outcome(
                &json!({ "players_found": 1, "players": [] }),
                "Jonathan Sirois"
            ),
            WaiverClaimOutcome::Unsettled
        );
        assert_eq!(
            waiver_claim_outcome(
                &json!({ "players_found": 1, "players": [{ "name": "Jonathan Sirois" }] }),
                "Jonathan Sirois"
            ),
            WaiverClaimOutcome::StillListed
        );
        assert_eq!(
            waiver_claim_outcome(
                &json!({ "players_found": 0, "players": [{ "name": "Jonathan Sirois" }] }),
                "Jonathan Sirois"
            ),
            WaiverClaimOutcome::StillListed
        );
        assert_eq!(
            waiver_claim_outcome(
                &json!({ "players_found": null, "players": [] }),
                "Jonathan Sirois"
            ),
            WaiverClaimOutcome::Unsettled
        );
        assert_eq!(
            waiver_claim_outcome(
                &json!({ "players_found": null, "players": [{ "name": "Francesco Montali" }] }),
                "Jonathan Sirois"
            ),
            WaiverClaimOutcome::Unsettled
        );
    }

    fn dialog_elements(items: &[(&str, &[&str])]) -> Vec<Element> {
        items
            .iter()
            .enumerate()
            .map(|(index, (text, ancestors))| Element {
                path: format!("t/{index}"),
                name: None,
                text: Some((*text).to_string()),
                value: None,
                enabled: true,
                shown: true,
                children: 0,
                ancestors: ancestors.iter().map(|name| (*name).to_string()).collect(),
                classes: Vec::new(),
            })
            .collect()
    }

    #[test]
    fn cap_dialog_parser_reads_preview_and_confirmation() {
        let before = dialog_elements(&[
            ("€3,400 p/w", &[]),
            ("€1,094,000", &[]),
            ("€2,500 p/w minimum cap impact", &["SliderContent"]),
            ("€105,000 p/w", &[]),
            ("€60,000 p/w", &[]),
            ("€47,000 p/w", &[]),
        ]);
        let parsed = parse_cap_dialog_elements(&before);
        assert_eq!(parsed["cap_impact_pw"], json!(3400));
        assert_eq!(parsed["minimum_cap_impact_pw"], json!(2500));
        assert_eq!(parsed["team_cap_pw"], json!(105000));
        assert_eq!(parsed["team_spend_pw"], json!(60000));
        assert_eq!(parsed["team_space_pw"], json!(47000));
        assert_eq!(parsed["gam_available"], json!(1094000));
        assert_eq!(parsed["confirmation"], Value::Null);

        let preview = dialog_elements(&[
            ("€2,500 p/w*", &[]),
            ("€1,049,000*", &[]),
            ("€2,500 p/w minimum cap impact", &["SliderContent"]),
            ("€105,000 p/w", &[]),
            ("€60,000 p/w", &[]),
            ("€47,000 p/w", &[]),
            (
                "By confirming, Duncan McGuire's salary cap impact will be reduced to €2,500 for the 2026 season and €45,000 will be deducted from the General Allocation money. Next season his salary cap impact will return to €3,400.",
                &[],
            ),
        ]);
        let parsed = parse_cap_dialog_elements(&preview);
        assert_eq!(parsed["cap_impact_pw"], json!(2500));
        assert_eq!(parsed["gam_available"], json!(1049000));
        assert!(parsed["confirmation"].as_str().unwrap().contains("€45,000"));
    }

    #[test]
    fn cap_dialog_parser_reads_portuguese_amounts_with_nbsp() {
        let elements = dialog_elements(&[
            ("3\u{a0}400\u{a0}€ p/s", &[]),
            ("1\u{a0}094\u{a0}000\u{a0}€", &[]),
            (
                "Mínimo de 2\u{a0}500\u{a0}€ p/s de impacto no limite",
                &["SliderContent"],
            ),
            ("105\u{a0}000\u{a0}€ p/s", &[]),
            ("60\u{a0}000\u{a0}€ p/s", &[]),
            ("47\u{a0}000\u{a0}€ p/s", &[]),
            (
                "Ao confirmar, o impacto no tecto salarial de Duncan McGuire será reduzido para 2\u{a0}500\u{a0}€ p/s para a época de 2026 e 45\u{a0}000\u{a0}€ serão deduzidos dos Fundos de Alocação Geral.",
                &[],
            ),
        ]);
        let parsed = parse_cap_dialog_elements(&elements);
        assert_eq!(parsed["cap_impact_pw"], json!(3400));
        assert_eq!(parsed["minimum_cap_impact_pw"], json!(2500));
        assert_eq!(parsed["team_cap_pw"], json!(105000));
        assert_eq!(parsed["team_spend_pw"], json!(60000));
        assert_eq!(parsed["team_space_pw"], json!(47000));
        assert_eq!(parsed["gam_available"], json!(1_094_000));
        assert!(
            parsed["confirmation"]
                .as_str()
                .unwrap()
                .contains("45\u{a0}000\u{a0}€")
        );
    }

    #[test]
    fn euro_amount_handles_full_numbers_and_suffixes() {
        assert_eq!(euro_amount("€3,400 p/w"), Some(3400));
        assert_eq!(euro_amount("€1,094,000"), Some(1_094_000));
        assert_eq!(euro_amount("€1.09M"), Some(1_090_000));
        assert_eq!(euro_amount("€629K"), Some(629_000));
        assert_eq!(euro_amount("N/A"), None);
    }

    #[test]
    fn mls_tools_validate_arguments_without_touching_the_bridge() {
        assert_eq!(
            read(&json!({"view": "not_a_view"})).unwrap_err().code,
            Code::InvalidArgument
        );
        assert_eq!(
            salary_cap_adjust(&json!({})).unwrap_err().code,
            Code::InvalidArgument
        );
        assert_eq!(
            salary_cap_adjust(&json!({
                "player": "Duncan McGuire",
                "cap_impact_pw": 2500,
                "step": 0
            }))
            .unwrap_err()
            .code,
            Code::InvalidArgument
        );
        assert_eq!(
            salary_cap_adjust(&json!({
                "player": "Duncan McGuire",
                "cap_impact_pw": -1
            }))
            .unwrap_err()
            .code,
            Code::InvalidArgument
        );
        assert_eq!(
            salary_cap_adjust(&json!({
                "player": "Duncan McGuire",
                "apply": true
            }))
            .unwrap_err()
            .code,
            Code::InvalidArgument
        );
        assert_eq!(
            waiver_claim(&json!({})).unwrap_err().code,
            Code::InvalidArgument
        );
    }
}
