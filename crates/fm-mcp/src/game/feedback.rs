//! Live Squad Loans (`SquadLoansCard`, #139) and Board / Supporter Feedback (`FeedbackCard`, #140)
//! readers composed in Rust over the UI bridge primitives (ADR 0011, ADR 0012).
//!
//! 100% fog-of-war safe: reads only what the live game UI shows.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::secondary_tabs::open_by_event;
use crate::game::transferroom::{group_scroll_cells, non_dash};
use crate::game::ui::{
    Element, find, not_confirmed, pause, plain, press, shown, wait_for, wait_for_panel,
};
use crate::reply::{ToolError, ToolResult};

const SQUAD_SCREEN: &str = "SquadScreen";
const CLUB_SCREEN: &str = "ClubScreen";
const LOANS_CARD: &str = "SquadLoansCard";
const FEEDBACK_CARD: &str = "FeedbackCard";

fn open_panel(screen: &str, panel: &str) -> Result<String, ToolError> {
    if !open_by_event(screen, panel)? {
        bridge::open_tab(Some(screen))?;
        wait_for_panel(panel, screen)?;
        pause();
    }
    let root = wait_for(panel, &format!("{panel} showing"), || {
        Ok(find(json!({ "name": panel, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown)
            .map(|el| el.path))
    })?;
    pause();
    Ok(root)
}

/// Parse one page of `SquadLoansCard`'s `PlayersTable` rows.
pub(crate) fn parse_loan_rows(texts: &[Element], scroll_path: &str) -> Vec<Value> {
    let grouped = group_scroll_cells(texts, scroll_path);
    let mut out = Vec::new();
    for cols in grouped.values() {
        let col2 = cols.get(&2).map(Vec::as_slice).unwrap_or(&[]);
        let player = col2
            .iter()
            .find(|el| {
                el.name.as_deref() == Some("primary-text")
                    || el.under("player-name-button-template")
            })
            .and_then(|el| plain(el))
            .or_else(|| col2.first().and_then(|el| plain(el)));
        let Some(player) = player else {
            continue;
        };
        let status = non_dash(cols.get(&1).and_then(|c| c.iter().find_map(|el| plain(el))));
        let club = non_dash(cols.get(&3).and_then(|c| c.iter().find_map(|el| plain(el))));
        let progress = non_dash(cols.get(&4).and_then(|c| c.iter().find_map(|el| plain(el))));
        let loan_end = non_dash(cols.get(&5).and_then(|c| c.iter().find_map(|el| plain(el))));
        let happiness = non_dash(cols.get(&6).and_then(|c| c.iter().find_map(|el| plain(el))));
        let appearances = cols
            .get(&7)
            .and_then(|c| c.iter().find_map(|el| plain(el)))
            .and_then(|s| s.parse::<u32>().ok());
        let assists = cols
            .get(&8)
            .and_then(|c| c.iter().find_map(|el| plain(el)))
            .and_then(|s| s.parse::<u32>().ok());
        let goals = cols
            .get(&9)
            .and_then(|c| c.iter().find_map(|el| plain(el)))
            .and_then(|s| s.parse::<u32>().ok());
        let form = non_dash(
            cols.get(&10)
                .and_then(|c| c.iter().find_map(|el| plain(el))),
        );
        let average_rating = non_dash(
            cols.get(&11)
                .and_then(|c| c.iter().find_map(|el| plain(el))),
        );

        out.push(json!({
            "player": player,
            "status": status,
            "club": club,
            "progress": progress,
            "loan_end": loan_end,
            "happiness": happiness,
            "appearances": appearances,
            "assists": assists,
            "goals": goals,
            "form": form,
            "average_rating": average_rating,
        }));
    }
    out
}

/// The `game_loans_read` tool (#139): open `SquadLoansCard` (`PLANTEL -> Empréstimos`) and read
/// loaned-out players (`section: "loans"`) or loan suggestions (`section: "suggestions"`).
pub fn loans_read(arguments: &Value) -> ToolResult {
    let section = arguments
        .get("section")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("loans");
    if !matches!(section, "loans" | "suggestions") {
        return Err(ToolError::invalid(
            format!("unknown loans section {section:?}"),
            "Pass section as loans or suggestions.",
        ));
    }
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, 100))
        .unwrap_or(50);

    let root = open_panel(SQUAD_SCREEN, LOANS_CARD)?;
    let buttons = shown(json!({ "type": "SIButton", "under": root, "limit": 15 }))?;
    let tab_btn = if section == "loans" {
        buttons
            .iter()
            .find(|b| b.under("SquadLoansCardPlayersOnLoanCompositionSet"))
    } else {
        buttons.iter().find(|b| {
            b.under("TabButtons") && !b.under("SquadLoansCardPlayersOnLoanCompositionSet")
        })
    };
    if let Some(btn) = tab_btn {
        press(btn)?;
        pause();
        pause();
    }

    let tabs_content = find(json!({ "name": "TabsContent", "under": root, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .map(|el| el.path);
    let tab_scope = if let Some(tc) = &tabs_content {
        let anchor = if section == "loans" {
            "SquadLoansCardPlayersOnLoanCompositionSetTab"
        } else {
            "SquadLoansCardNoLoanSuggestionsCompositionSetTab"
        };
        find(json!({ "name": anchor, "under": tc, "limit": 4 }))?
            .into_iter()
            .find(|el| el.shown)
            .map(|el| el.path)
            .unwrap_or_else(|| {
                if section == "loans" {
                    format!("{tc}/0")
                } else {
                    format!("{tc}/1")
                }
            })
    } else {
        root.clone()
    };

    let header = shown(json!({ "type": "SIText", "under": tab_scope, "limit": 30 }))?
        .iter()
        .find(|el| el.name.as_deref() == Some("title-text"))
        .and_then(plain);

    let scroll = find(json!({ "type": "SIScrollView", "under": tab_scope, "limit": 12 }))?
        .into_iter()
        .find(|el| el.shown && el.name.is_none() && el.under("PlayersTable"));

    if section == "loans" {
        let mut players: Vec<Value> = Vec::new();
        let mut seen: HashSet<(String, Option<String>)> = HashSet::new();
        if let Some(scroll) = scroll {
            let max = bridge::ui_set_value(&scroll.path, json!(0))
                .ok()
                .and_then(|v| v["max"].as_f64())
                .unwrap_or(0.0);
            pause();
            let mut offset = 0.0_f64;
            let mut stale = 0usize;
            for page in 0..15 {
                if page > 0 {
                    if players.len() >= limit || stale >= 2 || offset >= max {
                        break;
                    }
                    offset = (offset + 520.0).min(max);
                    if bridge::ui_set_value(&scroll.path, json!(offset)).is_err() {
                        break;
                    }
                    pause();
                }
                let texts = shown(json!({ "type": "SIText", "under": scroll.path, "limit": 800 }))?;
                let mut added = 0usize;
                for row in parse_loan_rows(&texts, &scroll.path) {
                    let key = (
                        row["player"].as_str().unwrap_or_default().to_lowercase(),
                        row["club"].as_str().map(str::to_lowercase),
                    );
                    if seen.insert(key) {
                        added += 1;
                        if players.len() < limit {
                            players.push(row);
                        }
                    }
                }
                if page > 0 {
                    if added == 0 {
                        stale += 1;
                    } else {
                        stale = 0;
                    }
                }
            }
            let _ = bridge::ui_set_value(&scroll.path, json!(0.0));
        }
        return Ok(json!({
            "fog_of_war_safe": true,
            "section": "loans",
            "header": header,
            "count": players.len(),
            "players": players,
        }));
    }

    // Suggestions tab: read any shown lines (often empty when no suggestions are active).
    let texts: Vec<String> = shown(json!({ "type": "SIText", "under": tab_scope, "limit": 120 }))?
        .iter()
        .filter_map(plain)
        .collect();
    Ok(json!({
        "fog_of_war_safe": true,
        "section": "suggestions",
        "header": header,
        "count": texts.len(),
        "texts": texts,
    }))
}

/// Extract `(grade, summary)` from the `feedback-summary-container` shared across all 5 tabs of
/// `FeedbackCard`.
pub(crate) fn parse_feedback_summary(texts: &[Element]) -> (Option<u32>, Option<String>) {
    let summary_els: Vec<&Element> = texts
        .iter()
        .filter(|el| el.under("feedback-summary-container") && !el.under("title"))
        .collect();
    let grade = summary_els
        .iter()
        .find_map(|el| plain(el).and_then(|t| t.parse::<u32>().ok()));
    let summary = summary_els
        .iter()
        .filter_map(|el| plain(el))
        .filter(|t| t.parse::<u32>().is_err())
        .max_by_key(|t| t.len());
    (grade, summary)
}

/// Parse `FeedbackCard` -> `overall` (`Desempenho Global`) breakdown, highlights and criticisms.
pub(crate) fn parse_feedback_overall(texts: &[Element]) -> Value {
    let (grade, summary) = parse_feedback_summary(texts);

    // Breakdown areas: ClubVision, Match, Recruitment, Tactics, Squad.
    let area_anchors = ["ClubVision", "Match", "Recruitment", "Tactics", "Squad"];
    let mut breakdown = Vec::new();
    for anchor in area_anchors {
        let group: Vec<&Element> = texts
            .iter()
            .filter(|el| el.under("Breakdown") && el.under(anchor))
            .collect();
        if group.is_empty() {
            continue;
        }
        let area_grade = group
            .iter()
            .find(|el| el.under("icon-grade-performance"))
            .and_then(|el| plain(el))
            .and_then(|t| t.parse::<u32>().ok());
        let non_grade: Vec<String> = group
            .iter()
            .filter(|el| !el.under("icon-grade-performance"))
            .filter_map(|el| plain(el))
            .collect();
        let label = non_grade.first().cloned();
        let comment = non_grade.get(1).cloned();
        breakdown.push(json!({
            "key": anchor.to_lowercase(),
            "label": label,
            "grade": area_grade,
            "comment": comment,
        }));
    }

    // Highlights & Criticisms appear under `HighlightsAndCriticism` in order:
    // heading 1 ("Destaques"), items, heading 2 ("Críticas"), items.
    let mut highlights = Vec::new();
    let mut criticisms = Vec::new();
    let mut bucket: Option<usize> = None;
    let hc_items: Vec<&Element> = texts
        .iter()
        .filter(|el| el.under("HighlightsAndCriticism") && !el.under("Title"))
        .collect();
    for el in hc_items {
        let Some(text) = plain(el) else { continue };
        if el.under("Lists") && !el.under("View") {
            bucket = Some(match bucket {
                None => 0,
                Some(n) => n + 1,
            });
            continue;
        }
        if el.under("View") {
            match bucket {
                Some(0) => highlights.push(text),
                Some(1) => criticisms.push(text),
                _ => highlights.push(text),
            }
        }
    }

    json!({
        "grade": grade,
        "summary": summary,
        "breakdown": breakdown,
        "highlights": highlights,
        "criticisms": criticisms,
    })
}

/// Parse `FeedbackCard` -> `tactics` (`Tácticas`) categories (`header` + reaction texts).
pub(crate) fn parse_feedback_tactics(texts: &[Element]) -> Value {
    let (grade, summary) = parse_feedback_summary(texts);
    let mut categories: Vec<Value> = Vec::new();
    let mut current_title: Option<String> = None;
    let mut current_items: Vec<String> = Vec::new();

    for el in texts {
        if el.under("feedback-summary-container")
            || el.under("board-supporter-buttons-container")
            || el.under("Tab-Buttons")
        {
            continue;
        }
        let Some(text) = plain(el) else { continue };
        if el.name.as_deref() == Some("header") {
            if let Some(title) = current_title.take() {
                categories.push(json!({
                    "title": title,
                    "items": std::mem::take(&mut current_items),
                }));
            }
            current_title = Some(text);
        } else if current_title.is_some() {
            current_items.push(text);
        }
    }
    if let Some(title) = current_title {
        categories.push(json!({
            "title": title,
            "items": current_items,
        }));
    }

    json!({
        "grade": grade,
        "summary": summary,
        "categories": categories,
    })
}

/// Parse `FeedbackCard` -> `squad` (`Plantel`) blocks (`DynamicDataTitle`, `SupportLevel`, summary,
/// and `ProCon` bullets).
pub(crate) fn parse_feedback_squad(texts: &[Element]) -> Value {
    let (grade, summary) = parse_feedback_summary(texts);
    let mut categories: Vec<Value> = Vec::new();
    let mut title: Option<String> = None;
    let mut level: Option<String> = None;
    let mut cat_summary: Option<String> = None;
    let mut items: Vec<String> = Vec::new();

    let flush = |categories: &mut Vec<Value>,
                 title: &mut Option<String>,
                 level: &mut Option<String>,
                 cat_summary: &mut Option<String>,
                 items: &mut Vec<String>| {
        if let Some(t) = title.take() {
            categories.push(json!({
                "title": t,
                "level": level.take(),
                "summary": cat_summary.take(),
                "items": std::mem::take(items),
            }));
        }
    };

    for el in texts {
        if el.under("feedback-summary-container")
            || el.under("board-supporter-buttons-container")
            || el.under("Tab-Buttons")
        {
            continue;
        }
        let Some(text) = plain(el) else { continue };
        match el.name.as_deref() {
            Some("DynamicDataTitle") => {
                flush(
                    &mut categories,
                    &mut title,
                    &mut level,
                    &mut cat_summary,
                    &mut items,
                );
                title = Some(text);
            }
            Some("SupportLevel") => {
                level = Some(text);
            }
            Some("ProCon") => {
                items.push(text);
            }
            _ if title.is_some() && el.under("Comments") && cat_summary.is_none() => {
                cat_summary = Some(text);
            }
            _ => {}
        }
    }
    flush(
        &mut categories,
        &mut title,
        &mut level,
        &mut cat_summary,
        &mut items,
    );

    json!({
        "grade": grade,
        "summary": summary,
        "categories": categories,
    })
}

/// Parse `FeedbackCard` -> `recruitment` (`Recrutamento`) signings feedback table.
pub(crate) fn parse_feedback_recruitment(texts: &[Element]) -> Value {
    let (grade, summary) = parse_feedback_summary(texts);
    let player_starts: Vec<usize> = texts
        .iter()
        .enumerate()
        .filter(|(_, el)| el.name.as_deref() == Some("primary-text") && el.under("IsPlayer"))
        .map(|(i, _)| i)
        .collect();

    let mut signings = Vec::new();
    for (idx, &start) in player_starts.iter().enumerate() {
        let end = player_starts.get(idx + 1).copied().unwrap_or(texts.len());
        let slice = &texts[start..end];
        let Some(name) = plain(&slice[0]) else {
            continue;
        };
        let nationality = slice
            .iter()
            .skip(1)
            .find(|el| el.under("NationLink"))
            .and_then(plain);
        let grade_idx = slice
            .iter()
            .position(|el| el.name.as_deref() == Some("grade-text"));
        let signing_grade = grade_idx
            .and_then(|i| plain(&slice[i]))
            .and_then(|s| s.parse::<u32>().ok());
        let feedback = grade_idx.and_then(|i| slice.get(i + 1)).and_then(plain);
        let mid_end = grade_idx.unwrap_or(slice.len());
        let mid_vals: Vec<String> = slice[1..mid_end]
            .iter()
            .filter(|el| !el.under("NationLink"))
            .filter_map(plain)
            .collect();
        let fee = mid_vals.first().cloned();
        let wage = mid_vals.get(1).cloned();

        signings.push(json!({
            "name": name,
            "nationality": nationality,
            "fee": fee,
            "wage": wage,
            "grade": signing_grade,
            "feedback": feedback,
        }));
    }

    json!({
        "grade": grade,
        "summary": summary,
        "signings": signings,
    })
}

/// Parse `FeedbackCard` -> `match` (`Jogo`) recent match feedback lines.
pub(crate) fn parse_feedback_match(texts: &[Element]) -> Value {
    let (grade, summary) = parse_feedback_summary(texts);
    let items: Vec<String> = texts
        .iter()
        .filter(|el| {
            !el.under("feedback-summary-container")
                && !el.under("board-supporter-buttons-container")
                && !el.under("Tab-Buttons")
                && !el.under("TIFO-TableHeaderTemplate")
        })
        .filter_map(plain)
        .collect();
    json!({
        "grade": grade,
        "summary": summary,
        "items": items,
    })
}

/// The `game_feedback_read` tool (#140): open `FeedbackCard` (`ClubScreen` / `Tácticas -> Feedback
/// de Tácticas`) and read Board or Supporters feedback across any of the 5 sections:
/// `overall`, `recruitment`, `match`, `tactics`, or `squad`.
pub fn feedback_read(arguments: &Value) -> ToolResult {
    let section = arguments
        .get("section")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("overall");
    let audience = arguments
        .get("audience")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("board");

    let tab_anchor = match section {
        "overall" => "FeedbackCardPerformanceGridCompositionSet",
        "recruitment" => "FeedbackCardRecruitmentGridCompositionSet",
        "match" => "FeedbackCardMatchGridCompositionSet",
        "tactics" => "FeedbackCardTacticsGridCompositionSet",
        "squad" => "FeedbackCardSquadGridCompositionSet",
        other => {
            return Err(ToolError::invalid(
                format!("unknown feedback section {other:?}"),
                "Pass section as overall, recruitment, match, tactics or squad.",
            ));
        }
    };
    let audience_btn_name = match audience {
        "board" => "Board-Vision-Button1",
        "supporters" => "Board-Vision-Button2",
        other => {
            return Err(ToolError::invalid(
                format!("unknown feedback audience {other:?}"),
                "Pass audience as board or supporters.",
            ));
        }
    };

    let root = open_panel(CLUB_SCREEN, FEEDBACK_CARD)?;

    // Switch to the requested section tab.
    let tab_btn = shown(json!({ "type": "SIButton", "under": root, "limit": 20 }))?
        .into_iter()
        .find(|b| b.under(tab_anchor));
    if let Some(btn) = tab_btn {
        press(&btn)?;
        pause();
        pause();
    }

    let tabs_content = find(json!({ "name": "TabsContent", "under": root, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .ok_or_else(|| not_confirmed(FEEDBACK_CARD, "TabsContent container not found"))?;
    let tab_scope = wait_for(FEEDBACK_CARD, "selected feedback tab showing", || {
        Ok(
            find(json!({ "name": tab_anchor, "under": tabs_content.path, "limit": 5 }))?
                .into_iter()
                .find(|el| el.shown)
                .map(|el| el.path),
        )
    })?;

    // Switch audience toggle (Board vs Supporters) inside the active tab.
    if let Some(aud_btn) = shown(json!({ "type": "SIButton", "under": tab_scope, "limit": 15 }))?
        .into_iter()
        .find(|b| b.name.as_deref() == Some(audience_btn_name))
    {
        press(&aud_btn)?;
        pause();
        pause();
    }

    let texts = shown(json!({ "type": "SIText", "under": tab_scope, "limit": 200 }))?;
    let mut body = match section {
        "overall" => parse_feedback_overall(&texts),
        "recruitment" => parse_feedback_recruitment(&texts),
        "match" => parse_feedback_match(&texts),
        "tactics" => parse_feedback_tactics(&texts),
        "squad" => parse_feedback_squad(&texts),
        _ => unreachable!(),
    };
    if let Some(obj) = body.as_object_mut() {
        obj.insert("fog_of_war_safe".into(), json!(true));
        obj.insert("section".into(), json!(section));
        obj.insert("audience".into(), json!(audience));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(path: &str, name: Option<&str>, text: &str, ancestors: &[&str]) -> Element {
        Element {
            path: path.to_string(),
            name: name.map(str::to_string),
            text: Some(text.to_string()),
            value: None,
            enabled: true,
            shown: true,
            children: 0,
            ancestors: ancestors.iter().map(|s| s.to_string()).collect(),
            classes: Vec::new(),
        }
    }

    #[test]
    fn parses_loaned_players_table() {
        let scroll = "0/6/0/PlayersTable/2/0";
        let texts = vec![
            el(
                "0/6/0/PlayersTable/2/0/0/0/1/0/1",
                None,
                "Prt",
                &["pc-button"],
            ),
            el(
                "0/6/0/PlayersTable/2/0/0/0/2/0/1",
                Some("primary-text"),
                "<color=\"#F9869C\"><link=\"0\">Afonso Miguel Sousa</link></color>",
                &["player-name-button-template"],
            ),
            el(
                "0/6/0/PlayersTable/2/0/0/0/3/0/1",
                Some("primary-text"),
                "Vitória de Setúbal",
                &["ClubLink"],
            ),
            el(
                "0/6/0/PlayersTable/2/0/0/0/5/0/1",
                Some("end-date-text"),
                "30/6/2030",
                &["hasenddate-visible"],
            ),
            el(
                "0/6/0/PlayersTable/2/0/0/0/6/0/1",
                Some("text"),
                "Muito feliz",
                &["View"],
            ),
            el("0/6/0/PlayersTable/2/0/0/0/7/0/0", None, "37", &["View"]),
            el("0/6/0/PlayersTable/2/0/0/0/8/0/0", None, "1", &["View"]),
            el("0/6/0/PlayersTable/2/0/0/0/9/0/0", None, "2", &["View"]),
            el(
                "0/6/0/PlayersTable/2/0/0/0/11/0/0",
                Some("text"),
                "6,83",
                &["ValidRating"],
            ),
        ];
        let rows = parse_loan_rows(&texts, scroll);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["player"], json!("Afonso Miguel Sousa"));
        assert_eq!(rows[0]["status"], json!("Prt"));
        assert_eq!(rows[0]["club"], json!("Vitória de Setúbal"));
        assert_eq!(rows[0]["loan_end"], json!("30/6/2030"));
        assert_eq!(rows[0]["happiness"], json!("Muito feliz"));
        assert_eq!(rows[0]["appearances"], json!(37));
        assert_eq!(rows[0]["assists"], json!(1));
        assert_eq!(rows[0]["goals"], json!(2));
        assert_eq!(rows[0]["average_rating"], json!("6,83"));
    }

    #[test]
    fn parses_feedback_tactics_categories() {
        let texts = vec![
            el(
                "0/1",
                Some("text"),
                "16",
                &["container", "feedback-summary-container"],
            ),
            el(
                "0/2",
                None,
                "Muito contentes com o estilo Tiki-Taka Vertical.",
                &["container", "feedback-summary-container"],
            ),
            el("0/3", Some("header"), "Formação", &["formation"]),
            el("0/4", None, "Nenhuma reacção", &["no-reactions-visible"]),
            el("0/5", Some("header"), "Ofensivo", &["attacking"]),
            el(
                "0/6",
                None,
                "Deliciados por a equipa estar a marcar muitos golos.",
                &["root", "View"],
            ),
        ];
        let parsed = parse_feedback_tactics(&texts);
        assert_eq!(parsed["grade"], json!(16));
        assert_eq!(
            parsed["summary"],
            json!("Muito contentes com o estilo Tiki-Taka Vertical.")
        );
        let cats = parsed["categories"].as_array().unwrap();
        assert_eq!(cats.len(), 2);
        assert_eq!(cats[0]["title"], json!("Formação"));
        assert_eq!(cats[0]["items"], json!(["Nenhuma reacção"]));
        assert_eq!(cats[1]["title"], json!("Ofensivo"));
        assert_eq!(
            cats[1]["items"],
            json!(["Deliciados por a equipa estar a marcar muitos golos."])
        );
    }

    #[test]
    fn parses_feedback_overall_and_squad() {
        let overall_texts = vec![
            el("0/1", Some("text"), "15", &["feedback-summary-container"]),
            el(
                "0/2",
                None,
                "Resumindo, a Direcção está agradada.",
                &["feedback-summary-container"],
            ),
            el(
                "0/3",
                Some("text"),
                "16",
                &["icon-grade-performance", "Tactics", "Breakdown"],
            ),
            el("0/4", None, "Tácticas", &["Tactics", "Breakdown"]),
            el("0/5", None, "Muito contentes.", &["Tactics", "Breakdown"]),
            el(
                "0/6",
                None,
                "Destaques",
                &["Lists", "HighlightsAndCriticism"],
            ),
            el(
                "0/7",
                None,
                "Vitória por 2-0.",
                &["View", "HighlightsAndCriticism"],
            ),
            el(
                "0/8",
                None,
                "Críticas",
                &["Lists", "HighlightsAndCriticism"],
            ),
            el(
                "0/9",
                None,
                "Derrota por 0-3.",
                &["View", "HighlightsAndCriticism"],
            ),
        ];
        let overall = parse_feedback_overall(&overall_texts);
        assert_eq!(overall["grade"], json!(15));
        assert_eq!(overall["breakdown"][0]["key"], json!("tactics"));
        assert_eq!(overall["breakdown"][0]["grade"], json!(16));
        assert_eq!(overall["highlights"], json!(["Vitória por 2-0."]));
        assert_eq!(overall["criticisms"], json!(["Derrota por 0-3."]));

        let squad_texts = vec![
            el("1/1", Some("text"), "15", &["feedback-summary-container"]),
            el(
                "1/2",
                Some("DynamicDataTitle"),
                "Ambiente no Clube",
                &["Main"],
            ),
            el("1/3", Some("SupportLevel"), "Muito bom", &["Comments"]),
            el("1/4", None, "Existe união.", &["Comments"]),
            el(
                "1/5",
                Some("ProCon"),
                "10 jogadores muito felizes.",
                &["View"],
            ),
        ];
        let squad = parse_feedback_squad(&squad_texts);
        assert_eq!(squad["categories"][0]["title"], json!("Ambiente no Clube"));
        assert_eq!(squad["categories"][0]["level"], json!("Muito bom"));
        assert_eq!(squad["categories"][0]["summary"], json!("Existe união."));
        assert_eq!(
            squad["categories"][0]["items"],
            json!(["10 jogadores muito felizes."])
        );
    }
}
