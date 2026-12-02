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
const SQUAD_SCREEN: &str = "SquadScreen";
const SQUAD_ATMOSPHERE_CARD: &str = "SquadAtmosphereCard";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const MENU: &str = "FloatingElement";
const VISION_LABELS: [&str; 2] = ["visão do clube", "club vision"];
const DYNAMICS_LABELS: [&str; 2] = ["dinâmica", "dynamics"];
const OVERVIEW_LABELS: [&str; 2] = ["visão geral", "overview"];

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
