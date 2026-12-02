//! Live club screens composed in Rust on the UI bridge primitives (ADR 0011): club vision and
//! board objectives (`ClubVisionCard`).

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::ui::{
    Element, find, not_confirmed, open_panels, pause, press, shown, strip_markup, wait_for,
    wait_for_panel,
};
use crate::reply::{ToolError, ToolResult};

const CLUB_SCREEN: &str = "ClubScreen";
const CLUB_VISION_CARD: &str = "ClubVisionCard";
const BUDGET_DIALOG: &str = "ClubBudgetAdjustmentDialog";
const ACTIONS_PANEL: &str = "HumanActionsControlPanelBlock";
const SQUAD_SCREEN: &str = "SquadScreen";
const SQUAD_ATMOSPHERE_CARD: &str = "SquadAtmosphereCard";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const MENU: &str = "FloatingElement";
const VISION_LABELS: [&str; 2] = ["visão do clube", "club vision"];
const DYNAMICS_LABELS: [&str; 2] = ["dinâmica", "dynamics"];
const OVERVIEW_LABELS: [&str; 2] = ["visão geral", "overview"];
const BUDGET_TILE_LABELS: [&str; 2] = ["orçamento para transferências/salários", "adjust budgets"];
const RESP_TILE_LABELS: [&str; 2] = ["responsabilidades", "responsibilities"];

fn panel_open(panel: &str) -> Result<bool, ToolError> {
    Ok(open_panels()?.iter().any(|open| open == panel))
}

fn plain(el: &Element) -> Option<String> {
    let text = strip_markup(el.text.as_deref()?);
    (!text.is_empty()).then_some(text)
}

fn is_vision_label(label: &str) -> bool {
    let lower = label.trim().to_lowercase();
    VISION_LABELS.iter().any(|want| lower == *want)
}

/// Ensure `ClubVisionCard` is open, navigating via `ClubScreen` -> "Visão do Clube" ->
/// "Visão do Clube" (`NavEntry`) when needed.
fn open_club_vision() -> Result<String, ToolError> {
    if !panel_open(CLUB_VISION_CARD)? {
        if !panel_open(CLUB_SCREEN)? {
            bridge::open_tab(Some(CLUB_SCREEN))?;
            wait_for_panel(CLUB_VISION_CARD, CLUB_SCREEN)?;
            pause();
        }
        let tab = wait_for(CLUB_VISION_CARD, "the Club Vision tab showing", || {
            Ok(shown(json!({"type": "SIText", "limit": 80}))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS) && plain(el).as_deref().is_some_and(is_vision_label)
                }))
        })?;
        press(&tab)?;
        let entry = wait_for(CLUB_VISION_CARD, "the Club Vision menu opening", || {
            let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next() else {
                return Ok(None);
            };
            Ok(
                shown(json!({"type": "SIText", "under": menu.path, "limit": 30}))?
                    .into_iter()
                    .find(|el| {
                        el.name.as_deref() == Some("NavEntry")
                            && plain(el).as_deref().is_some_and(is_vision_label)
                    }),
            )
        })?;
        press(&entry)?;
        wait_for_panel(CLUB_VISION_CARD, CLUB_VISION_CARD)?;
        pause();
    }
    find(json!({"name": CLUB_VISION_CARD, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                CLUB_VISION_CARD,
                "ClubVisionCard is open but no element carries its name",
            )
        })
}

/// Parse the text elements of `ClubVisionCard` into board rating, culture, objectives and
/// highlights.
pub(crate) fn parse_club_vision(texts: &[(Option<String>, String)]) -> Value {
    let mut board_grade: Option<String> = None;
    let mut grades_text: Vec<String> = Vec::new();
    let mut culture: Vec<String> = Vec::new();
    let mut objectives: Vec<Value> = Vec::new();
    let mut highlights: Vec<String> = Vec::new();

    let mut in_highlights = false;
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        let lower = text.to_lowercase();
        if lower.contains("maiores destaques") || lower.contains("highlights") {
            in_highlights = true;
            i += 1;
            continue;
        }
        if in_highlights
            && (lower.contains("plano para 5 anos")
                || lower.contains("five year plan")
                || lower.contains("fazer pedido"))
        {
            in_highlights = false;
        }

        match name.as_deref() {
            Some("grade-value") => {
                if board_grade.is_none() {
                    board_grade = Some(text.clone());
                }
            }
            Some("grade-text") => grades_text.push(text.clone()),
            Some("ClubVisionName") => {
                // Objectives are immediately followed by ImportanceText and ObjectiveProgressText.
                let next_imp = texts
                    .get(i + 1)
                    .filter(|(n, _)| n.as_deref() == Some("ImportanceText"))
                    .map(|(_, t)| t.clone());
                let next_prog = texts
                    .get(i + 2)
                    .filter(|(n, _)| n.as_deref() == Some("ObjectiveProgressText"))
                    .map(|(_, t)| t.clone());
                if next_imp.is_some() || next_prog.is_some() {
                    objectives.push(json!({
                        "objective": text,
                        "importance": next_imp,
                        "progress": next_prog,
                    }));
                    i += 1 + usize::from(next_imp.is_some()) + usize::from(next_prog.is_some());
                    continue;
                }
                culture.push(text.clone());
            }
            None if in_highlights => {
                highlights.push(text.clone());
            }
            _ => {}
        }
        i += 1;
    }

    json!({
        "board_grade": board_grade,
        "board_mood": grades_text.first().cloned(),
        "supporters_mood": grades_text.get(1).cloned(),
        "culture": culture,
        "objectives": objectives,
        "highlights": highlights,
    })
}

/// The `game_club_vision_read` tool: open `ClubVisionCard` and read the board's rating, club
/// culture, current objectives (with importance and progress) and board highlights/criticisms.
pub fn club_vision_read(_arguments: &Value) -> ToolResult {
    let card = open_club_vision()?;
    let raw = shown(json!({"type": "SIText", "under": card, "limit": 120}))?;
    let texts: Vec<(Option<String>, String)> = raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect();
    Ok(parse_club_vision(&texts))
}

fn matches_any(label: &str, candidates: &[&str]) -> bool {
    let lower = label.trim().to_lowercase();
    candidates.iter().any(|want| lower == *want)
}

/// Ensure `SquadAtmosphereCard` is open via `SquadScreen` -> "Dinâmica" -> "Visão Geral".
fn open_squad_dynamics() -> Result<String, ToolError> {
    if !panel_open(SQUAD_ATMOSPHERE_CARD)? {
        if !panel_open(SQUAD_SCREEN)? {
            bridge::open_tab(Some(SQUAD_SCREEN))?;
            wait_for_panel(SQUAD_ATMOSPHERE_CARD, SQUAD_SCREEN)?;
            pause();
        }
        let tab = wait_for(SQUAD_ATMOSPHERE_CARD, "the Dynamics tab showing", || {
            Ok(shown(json!({"type": "SIText", "limit": 80}))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|l| matches_any(l, &DYNAMICS_LABELS))
                }))
        })?;
        press(&tab)?;
        let entry = wait_for(SQUAD_ATMOSPHERE_CARD, "the Dynamics menu opening", || {
            let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next() else {
                return Ok(None);
            };
            Ok(
                shown(json!({"type": "SIText", "under": menu.path, "limit": 30}))?
                    .into_iter()
                    .find(|el| {
                        el.name.as_deref() == Some("NavEntry")
                            && plain(el)
                                .as_deref()
                                .is_some_and(|l| matches_any(l, &OVERVIEW_LABELS))
                    }),
            )
        })?;
        press(&entry)?;
        wait_for_panel(SQUAD_ATMOSPHERE_CARD, SQUAD_ATMOSPHERE_CARD)?;
        pause();
    }
    find(json!({"name": SQUAD_ATMOSPHERE_CARD, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                SQUAD_ATMOSPHERE_CARD,
                "SquadAtmosphereCard is open but no element carries its name",
            )
        })
}

/// Parse the text elements of `SquadAtmosphereCard` into squad issues, unhappy summary, social
/// groups and player happiness entries.
pub(crate) fn parse_squad_dynamics(texts: &[(Option<String>, String)]) -> Value {
    let mut issues: Vec<Value> = Vec::new();
    let mut social_groups: Vec<Value> = Vec::new();
    let mut players: Vec<Value> = Vec::new();
    let mut unhappy_summary: Option<String> = None;
    let mut squad_size: Option<String> = None;

    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        let lower = text.to_lowercase();

        // Issue row pattern: (None, severity), (Some("primary-text"), player), (None, reason),
        // (None, support), (None, oppose), (None, promise).
        if name.is_none()
            && texts
                .get(i + 1)
                .is_some_and(|(n, _)| n.as_deref() == Some("primary-text"))
            && texts.get(i + 2).is_some_and(|(n, _)| n.is_none())
            && texts.get(i + 5).is_some()
        {
            issues.push(json!({
                "severity": text,
                "player": texts[i + 1].1,
                "reason": texts[i + 2].1,
                "support": texts[i + 3].1,
                "oppose": texts[i + 4].1,
                "promise": texts[i + 5].1,
            }));
            i += 6;
            continue;
        }

        if lower.contains("descontentes") || lower.contains("unhappy") {
            unhappy_summary = Some(text.clone());
            i += 1;
            continue;
        }
        if lower.starts_with("jogadores da equipa") || lower.starts_with("squad players") {
            squad_size = Some(text.clone());
            i += 1;
            continue;
        }
        // Social group pair: ("text", group_name) followed by ("text", numeric count).
        if name.as_deref() == Some("text")
            && text.parse::<u32>().is_err()
            && let Some((Some(next_name), next_text)) = texts.get(i + 1)
            && next_name == "text"
            && let Ok(count) = next_text.parse::<u32>()
        {
            social_groups.push(json!({
                "group": text,
                "count": count,
            }));
            i += 2;
            continue;
        }
        // Player happiness pair: ("primary-text", player_name) followed by ("text", mood).
        if name.as_deref() == Some("primary-text") {
            let mood = texts
                .get(i + 1)
                .filter(|(n, _)| n.as_deref() == Some("text"))
                .map(|(_, t)| t.clone());
            players.push(json!({
                "player": text,
                "happiness": mood,
            }));
            i += 1 + usize::from(mood.is_some());
            continue;
        }
        i += 1;
    }

    json!({
        "unhappy_summary": unhappy_summary,
        "squad_size": squad_size,
        "issues_count": issues.len(),
        "issues": issues,
        "social_groups": social_groups,
        "players": players,
    })
}

/// The `game_squad_dynamics_read` tool: open `SquadAtmosphereCard` (`SquadScreen` -> Dinâmica ->
/// Visão Geral) and read player issues, unhappy summary, social groups and squad happiness.
pub fn squad_dynamics_read(_arguments: &Value) -> ToolResult {
    let card = open_squad_dynamics()?;
    let raw = shown(json!({"type": "SIText", "under": card, "limit": 120}))?;
    let texts: Vec<(Option<String>, String)> = raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect();
    Ok(parse_squad_dynamics(&texts))
}

/// Press one of the action tiles on `ClubScreen`'s `HumanActionsControlPanelBlock` by matching its
/// `action-name-large-text` label and pressing the sibling `action-button` inside the same tile.
fn press_club_action_tile(step: &str, labels: &[&str]) -> Result<(), ToolError> {
    if !panel_open(CLUB_SCREEN)? {
        bridge::open_tab(Some(CLUB_SCREEN))?;
        wait_for_panel(step, CLUB_SCREEN)?;
        pause();
    }
    let panel = wait_for(step, "HumanActionsControlPanelBlock showing", || {
        Ok(find(json!({"name": ACTIONS_PANEL, "limit": 3}))?
            .into_iter()
            .next())
    })?;
    let title_el = shown(json!({
        "name": "action-name-large-text",
        "under": panel.path,
        "limit": 10
    }))?
    .into_iter()
    .find(|el| plain(el).as_deref().is_some_and(|l| matches_any(l, labels)))
    .ok_or_else(|| {
        not_confirmed(
            step,
            format!("no ClubScreen action tile matches {labels:?}"),
        )
    })?;
    // Both `action-name-large-text` and `action-button` sit under the same tile container
    // (6 segments above `action-name-large-text`).
    let parts: Vec<&str> = title_el.path.split('/').collect();
    let tile_root = parts[..parts.len().saturating_sub(6)].join("/");
    let btn = find(json!({
        "name": "action-button",
        "type": "SIButton",
        "under": tile_root,
        "limit": 2
    }))?
    .into_iter()
    .next()
    .ok_or_else(|| not_confirmed(step, "the ClubScreen tile has no action-button"))?;
    press(&btn)?;
    pause();
    Ok(())
}

fn read_budget_dialog(dlg: &str) -> Result<Value, ToolError> {
    let texts: Vec<(Option<String>, String)> =
        shown(json!({"type": "SIText", "under": dlg, "limit": 30}))?
            .into_iter()
            .filter_map(|el| {
                let text = plain(&el)?;
                Some((el.name, text))
            })
            .collect();
    let mut wage_budget = None;
    let mut transfer_budget = None;
    let mut current_spend = None;
    for (i, (name, text)) in texts.iter().enumerate() {
        let lower = text.to_lowercase();
        if (lower == "salários" || lower == "wage budget")
            && let Some((_, next)) = texts.get(i + 1)
        {
            wage_budget = Some(next.clone());
        } else if (lower == "transferências" || lower == "transfer budget")
            && let Some((_, next)) = texts.get(i + 1)
        {
            transfer_budget = Some(next.clone());
        } else if name.as_deref() == Some("CurrentSpendText") {
            current_spend = Some(text.clone());
        }
    }
    Ok(json!({
        "wage_budget": wage_budget,
        "transfer_budget": transfer_budget,
        "current_spend": current_spend,
    }))
}

fn close_budget_dialog(dlg: &str, confirm: bool) -> Result<String, ToolError> {
    let want: &[&str] = if confirm {
        &["entendi", "confirmar", "confirm", "ok"]
    } else {
        &["cancelar", "cancel"]
    };
    let btn = shown(json!({"name": "label", "under": dlg, "limit": 10}))?
        .into_iter()
        .find(|el| plain(el).as_deref().is_some_and(|l| matches_any(l, want)))
        .ok_or_else(|| {
            not_confirmed(
                BUDGET_DIALOG,
                format!("ClubBudgetAdjustmentDialog shows no button matching {want:?}"),
            )
        })?;
    let label = plain(&btn).unwrap_or_default();
    press(&btn)?;
    pause();
    Ok(label)
}

/// The `game_budget_adjust` tool: open `ClubBudgetAdjustmentDialog` from `ClubScreen`, read
/// transfer and wage budgets, optionally move the `SISlider` to `ratio` (0.0 = max transfer,
/// 1.0 = max wage, or whatever the game's slider range maps to), and either confirm (`confirm:
/// true`) or cancel (`confirm: false`, default).
pub fn budget_adjust(arguments: &Value) -> ToolResult {
    let ratio = arguments.get("ratio").and_then(Value::as_f64);
    if let Some(r) = ratio
        && !(0.0..=1.0).contains(&r)
    {
        return Err(ToolError::invalid(
            format!("ratio {r} must be between 0.0 and 1.0"),
            "Pass ratio as a fraction between 0.0 and 1.0.",
        ));
    }
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if !panel_open(BUDGET_DIALOG)? {
        press_club_action_tile(BUDGET_DIALOG, &BUDGET_TILE_LABELS)?;
        wait_for_panel(BUDGET_DIALOG, BUDGET_DIALOG)?;
        pause();
    }
    let dlg = find(json!({"name": BUDGET_DIALOG, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(BUDGET_DIALOG, "ClubBudgetAdjustmentDialog has no root"))?;

    let before = read_budget_dialog(&dlg)?;
    let slider_reply = if let Some(r) = ratio {
        let slider = find(json!({"type": "SISlider", "under": dlg, "limit": 3}))?
            .into_iter()
            .next()
            .ok_or_else(|| not_confirmed(BUDGET_DIALOG, "no SISlider on budget dialog"))?;
        // Probe current range, then set value = min + r * (max - min).
        let probe = bridge::ui_set_value(&slider.path, json!(0.0))?;
        let min = probe["min"].as_f64().unwrap_or(0.0);
        let max = probe["max"].as_f64().unwrap_or(100.0);
        let target = min + r * (max - min);
        let set = bridge::ui_set_value(&slider.path, json!(target))?;
        pause();
        Some(set)
    } else {
        None
    };

    let after = read_budget_dialog(&dlg)?;
    let closed_with = close_budget_dialog(&dlg, confirm)?;

    Ok(json!({
        "confirmed": confirm,
        "closed_with": closed_with,
        "before": before,
        "after": after,
        "slider": slider_reply,
    }))
}

fn open_responsibilities_menu() -> Result<String, ToolError> {
    let step = "open staff responsibilities";
    let has_resp = |menu: &str| -> Result<bool, ToolError> {
        Ok(!shown(json!({"name": "RespNameText", "under": menu, "limit": 3}))?.is_empty())
    };
    if let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next()
        && has_resp(&menu.path)?
    {
        return Ok(menu.path);
    }
    press_club_action_tile(step, &RESP_TILE_LABELS)?;
    let menu = wait_for(step, "the Staff Responsibilities menu opening", || {
        let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next() else {
            return Ok(None);
        };
        Ok(has_resp(&menu.path)?.then_some(menu.path))
    })?;
    Ok(menu)
}

pub(crate) fn parse_responsibilities(texts: &[(Option<String>, String)]) -> Vec<Value> {
    let mut group: Option<String> = None;
    let mut items = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        match name.as_deref() {
            Some("ResponsibilityGroupName") => {
                group = Some(text.clone());
                i += 1;
            }
            Some("RespNameText") => {
                let mut description = None;
                let mut person = None;
                let mut job = None;
                let mut action = None;
                let mut j = i + 1;
                while j < texts.len() {
                    match texts[j].0.as_deref() {
                        Some("RespNameText") | Some("ResponsibilityGroupName") => break,
                        Some("RespDescription") => description = Some(texts[j].1.clone()),
                        Some("PersonName") => person = Some(texts[j].1.clone()),
                        Some("PersonJob") => job = Some(texts[j].1.clone()),
                        Some("text") => {
                            let l = texts[j].1.to_lowercase();
                            if l == "delegar"
                                || l == "delegate"
                                || l.contains("assumir controlo")
                                || l.contains("take control")
                            {
                                action = Some(texts[j].1.clone());
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                items.push(json!({
                    "group": group,
                    "responsibility": text,
                    "description": description,
                    "person": person,
                    "job": job,
                    "action": action,
                }));
                i = j;
            }
            _ => i += 1,
        }
    }
    items
}

/// The `game_staff_responsibilities_read` tool: open `ClubScreen` -> "Responsabilidades" and read
/// every responsibility group, item, current assignee and available action ("Delegar" / "Assumir
/// controlo").
pub fn staff_responsibilities_read(_arguments: &Value) -> ToolResult {
    let menu = open_responsibilities_menu()?;
    let raw = shown(json!({"type": "SIText", "under": menu, "limit": 120}))?;
    let texts: Vec<(Option<String>, String)> = raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect();
    let items = parse_responsibilities(&texts);
    Ok(json!({
        "count": items.len(),
        "responsibilities": items,
    }))
}

/// The `game_staff_responsibilities_set` tool: find a responsibility matching `responsibility` on
/// `ClubScreen` -> "Responsabilidades" and toggle it by pressing its "Delegar" / "Assumir controlo"
/// button, confirming by reading the assignee/action back.
pub fn staff_responsibilities_set(arguments: &Value) -> ToolResult {
    let want = arguments
        .get("responsibility")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "responsibility must be a non-empty name or substring",
                "Call game_staff_responsibilities_read to see the responsibility names.",
            )
        })?;
    let menu = open_responsibilities_menu()?;
    let raw = shown(json!({"type": "SIText", "under": menu, "limit": 120}))?;
    let needle = want.to_lowercase();

    // Find the matching RespNameText and its following Delegar / Assumir controlo button.
    let mut found_idx = None;
    for (idx, el) in raw.iter().enumerate() {
        if el.name.as_deref() == Some("RespNameText")
            && plain(el)
                .as_deref()
                .is_some_and(|t| t.to_lowercase().contains(&needle))
        {
            found_idx = Some(idx);
            break;
        }
    }
    let Some(start) = found_idx else {
        return Err(ToolError::new(
            crate::reply::Code::NotFound,
            crate::reply::Backend::GameBridge,
            format!("no responsibility matches {want:?}"),
            "Call game_staff_responsibilities_read to see the available responsibilities.",
        ));
    };
    let matched_name = plain(&raw[start]).unwrap_or_default();
    let mut action_el: Option<Element> = None;
    let mut before_person = None;
    for el in &raw[start + 1..] {
        if matches!(
            el.name.as_deref(),
            Some("RespNameText") | Some("ResponsibilityGroupName")
        ) {
            break;
        }
        if el.name.as_deref() == Some("PersonName") {
            before_person = plain(el);
        }
        if el.name.as_deref() == Some("text")
            && let Some(t) = plain(el)
        {
            let l = t.to_lowercase();
            if l == "delegar"
                || l == "delegate"
                || l.contains("assumir controlo")
                || l.contains("take control")
            {
                action_el = Some(el.clone());
                break;
            }
        }
    }
    let Some(btn) = action_el else {
        return Err(not_confirmed(
            "set responsibility",
            format!("{matched_name:?} has no Delegar / Assumir controlo button"),
        ));
    };
    let pressed_action = plain(&btn).unwrap_or_default();
    press(&btn)?;
    pause();

    // Read back the updated row.
    let after_raw = shown(json!({"type": "SIText", "under": menu, "limit": 120}))?;
    let after_texts: Vec<(Option<String>, String)> = after_raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect();
    let after_item = parse_responsibilities(&after_texts)
        .into_iter()
        .find(|row| row["responsibility"] == json!(matched_name));

    Ok(json!({
        "confirmed": true,
        "responsibility": matched_name,
        "pressed": pressed_action,
        "before_person": before_person,
        "after": after_item,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_board_grade_culture_objectives_and_highlights() {
        let rows = vec![
            (Some("grade-value".into()), "17".into()),
            (Some("grade-text".into()), "Deliciados".into()),
            (Some("grade-text".into()), "Radiantes".into()),
            (
                Some("ClubVisionName".into()),
                "Fazer progressos dentro e fora do campo".into(),
            ),
            (None, "Maiores destaques e críticas".into()),
            (None, "Contentes com a Taça MLS.".into()),
            (Some("text".into()), "Plano para 5 anos".into()),
            (
                Some("ClubVisionName".into()),
                "Terminar a MLS nos lugares de meio da tabela".into(),
            ),
            (Some("ImportanceText".into()), "Exigido".into()),
            (Some("ObjectiveProgressText".into()), "Agradados".into()),
        ];
        let parsed = parse_club_vision(&rows);
        assert_eq!(parsed["board_grade"], json!("17"));
        assert_eq!(parsed["board_mood"], json!("Deliciados"));
        assert_eq!(parsed["supporters_mood"], json!("Radiantes"));
        assert_eq!(
            parsed["culture"],
            json!(["Fazer progressos dentro e fora do campo"])
        );
        assert_eq!(parsed["highlights"], json!(["Contentes com a Taça MLS."]));
        assert_eq!(
            parsed["objectives"],
            json!([{
                "objective": "Terminar a MLS nos lugares de meio da tabela",
                "importance": "Exigido",
                "progress": "Agradados",
            }])
        );
    }
}
