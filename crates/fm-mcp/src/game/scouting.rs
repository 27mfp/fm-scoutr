//! Live scouting and recruitment focus screens composed in Rust on the UI bridge primitives
//! (ADR 0011):
//! - `RecruitmentFocusTool` (`RecruitmentScreen` -> "Observação" -> "Foco de Recrutamento")
//! - `RecruitmentScoutAssignmentsCard` (`Observação` -> "Tarefas")
//! - `ScoutingRangeCard` (`Observação` -> "Âmbito de Observação")
//! - `RecruitmentScoutPrioritiesCard` (`Observação` -> "Prioridades do Olheiro")

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::ui::{
    Element, find, not_confirmed, open_panels, pause, press, shown, strip_markup, wait_for,
    wait_for_panel,
};
use crate::reply::{ToolError, ToolResult};

const RECRUITMENT_SCREEN: &str = "RecruitmentScreen";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const MENU: &str = "FloatingElement";
const SCOUTING_TABS: [&str; 2] = ["observação", "scouting"];

const FOCUS_TOOL: &str = "RecruitmentFocusTool";
const ASSIGNMENTS_CARD: &str = "RecruitmentScoutAssignmentsCard";
const RANGE_CARD: &str = "ScoutingRangeCard";
const PRIORITIES_CARD: &str = "RecruitmentScoutPrioritiesCard";

const FOCUS_ENTRIES: [&str; 2] = ["foco de recrutamento", "recruitment focuses"];
const ASSIGNMENTS_ENTRIES: [&str; 2] = ["tarefas", "assignments"];
const RANGE_ENTRIES: [&str; 2] = ["âmbito de observação", "scouting range"];
const PRIORITIES_ENTRIES: [&str; 2] = ["prioridades do olheiro", "scout priorities"];

fn panel_open(panel: &str) -> Result<bool, ToolError> {
    Ok(open_panels()?.iter().any(|open| open == panel))
}

fn plain(el: &Element) -> Option<String> {
    let text = strip_markup(el.text.as_deref()?);
    (!text.is_empty()).then_some(text)
}

fn matches_any(label: &str, candidates: &[&str]) -> bool {
    let lower = label.trim().to_lowercase();
    candidates.iter().any(|want| lower == *want)
}

/// Navigate `RecruitmentScreen` -> "Observação" -> `entry_labels` and wait for `target_panel`.
fn open_scouting_panel(target_panel: &str, entry_labels: &[&str]) -> Result<String, ToolError> {
    if !panel_open(target_panel)? {
        if !panel_open(RECRUITMENT_SCREEN)? {
            bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
            wait_for_panel(target_panel, RECRUITMENT_SCREEN)?;
            pause();
        }
        let tab = wait_for(target_panel, "the Scouting tab showing", || {
            Ok(shown(json!({"type": "SIText", "limit": 80}))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|l| matches_any(l, &SCOUTING_TABS))
                }))
        })?;
        press(&tab)?;
        let entry = wait_for(target_panel, "the Scouting menu opening", || {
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
                                .is_some_and(|l| matches_any(l, entry_labels))
                    }),
            )
        })?;
        press(&entry)?;
        wait_for_panel(target_panel, target_panel)?;
        pause();
    }
    find(json!({"name": target_panel, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                target_panel,
                format!("{target_panel} is open but no element carries its name"),
            )
        })
}

fn read_texts(root: &str) -> Result<Vec<(Option<String>, String)>, ToolError> {
    let raw = shown(json!({"type": "SIText", "under": root, "limit": 120}))?;
    Ok(raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect())
}

pub(crate) fn parse_focuses(texts: &[(Option<String>, String)]) -> Value {
    let mut header: Option<String> = None;
    let mut focuses: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        if name.as_deref() == Some("HeaderTitle") {
            header = Some(text.clone());
            i += 1;
            continue;
        }
        // Focus row pattern: ("text", region), (None, "34 resultados")
        if name.as_deref() == Some("text")
            && let Some((None, results_text)) = texts.get(i + 1)
            && (results_text.to_lowercase().contains("resultado")
                || results_text.to_lowercase().contains("result"))
        {
            let count = results_text
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u32>().ok());
            focuses.push(json!({
                "name": text,
                "results": results_text,
                "count": count,
            }));
            i += 2;
            continue;
        }
        i += 1;
    }
    json!({
        "section": "focuses",
        "header": header,
        "count": focuses.len(),
        "focuses": focuses,
    })
}

pub(crate) fn parse_assignments(texts: &[(Option<String>, String)]) -> Value {
    let mut summary: Option<String> = None;
    let mut scouts: Vec<Value> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        let lower = text.to_lowercase();
        if lower.contains("tarefas activas") || lower.contains("active assignments") {
            summary = Some(text.clone());
        } else if name.as_deref() == Some("primary-text") && !seen.contains(text) {
            let role = texts
                .get(i + 1)
                .filter(|(n, _)| matches!(n.as_deref(), Some("text") | Some("scout-job-text")))
                .map(|(_, t)| t.clone());
            seen.push(text.clone());
            scouts.push(json!({
                "name": text,
                "role": role,
            }));
        }
        i += 1;
    }
    json!({
        "section": "assignments",
        "summary": summary,
        "scouts_count": scouts.len(),
        "scouts": scouts,
    })
}

pub(crate) fn parse_range(texts: &[(Option<String>, String)]) -> Value {
    let mut budget: Option<String> = None;
    let mut packages: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        if name.as_deref() == Some("scouting-budget-value-text") {
            budget = Some(text.clone());
        } else if name.as_deref() == Some("text")
            && let Some((Some(n1), cost)) = texts.get(i + 1)
            && n1 == "text"
            && (cost.contains('€') || cost.contains('£') || cost.contains('$'))
        {
            let desc = texts
                .get(i + 2)
                .filter(|(n, _)| n.as_deref() == Some("text"))
                .map(|(_, t)| t.clone());
            packages.push(json!({
                "name": text,
                "cost": cost,
                "description": desc,
            }));
            i += 2 + usize::from(desc.is_some());
            continue;
        }
        i += 1;
    }
    json!({
        "section": "range",
        "budget_remaining": budget,
        "packages": packages,
    })
}

pub(crate) fn parse_priorities(texts: &[(Option<String>, String)]) -> Value {
    let mut players: Vec<Value> = Vec::new();
    for (i, (name, text)) in texts.iter().enumerate() {
        if name.as_deref() == Some("primary-text") {
            let rank = i
                .checked_sub(1)
                .and_then(|p| texts.get(p))
                .map(|(_, t)| t.clone());
            let grade = texts
                .get(i + 1)
                .filter(|(n, _)| n.as_deref() == Some("grade-text"))
                .map(|(_, t)| t.clone());
            players.push(json!({
                "rank": rank,
                "player": text,
                "grade": grade,
            }));
        }
    }
    json!({
        "section": "priorities",
        "count": players.len(),
        "players": players,
    })
}

/// The `game_scouting_read` tool: read live recruitment focuses, scout assignments, scouting range
/// packages, or scout priorities from `RecruitmentScreen` -> "Observação".
pub fn scouting_read(arguments: &Value) -> ToolResult {
    let section = arguments
        .get("section")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("focuses");
    match section {
        "focuses" => {
            let root = open_scouting_panel(FOCUS_TOOL, &FOCUS_ENTRIES)?;
            Ok(parse_focuses(&read_texts(&root)?))
        }
        "assignments" => {
            let root = open_scouting_panel(ASSIGNMENTS_CARD, &ASSIGNMENTS_ENTRIES)?;
            Ok(parse_assignments(&read_texts(&root)?))
        }
        "range" => {
            let root = open_scouting_panel(RANGE_CARD, &RANGE_ENTRIES)?;
            Ok(parse_range(&read_texts(&root)?))
        }
        "priorities" => {
            let root = open_scouting_panel(PRIORITIES_CARD, &PRIORITIES_ENTRIES)?;
            Ok(parse_priorities(&read_texts(&root)?))
        }
        other => Err(ToolError::invalid(
            format!("unknown scouting section {other:?}"),
            "Pass section as focuses, assignments, range or priorities.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_recruitment_focuses() {
        let rows = vec![
            (Some("HeaderTitle".into()), "Focos (2)".into()),
            (Some("text".into()), "América do Norte".into()),
            (None, "34 resultados".into()),
            (Some("text".into()), "A Decorrer".into()),
            (Some("text".into()), "34".into()),
        ];
        let parsed = parse_focuses(&rows);
        assert_eq!(parsed["count"], json!(1));
        assert_eq!(parsed["focuses"][0]["name"], json!("América do Norte"));
        assert_eq!(parsed["focuses"][0]["count"], json!(34));
    }

    #[test]
    fn rejects_unknown_section_before_bridge() {
        let err = scouting_read(&json!({"section": "bogus"})).unwrap_err();
        assert_eq!(err.code, crate::reply::Code::InvalidArgument);
    }
}
