//! The youth intake: the squad screen's "Camadas Jovens" -> "Candidatos da formação" page.
//!
//! Before the intake day the page previews the coming intake: a verdict, and per position a
//! comment, how many prospects are coming and a grade. From the intake day it lists the
//! candidates themselves, each a player link that `game_player_action` can act on (offer a youth
//! contract, release). Beside both, the page shows the club's facilities and its youth teams'
//! development levels.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::labels;
use crate::game::secondary_tabs::open_by_event;
use crate::game::ui::{
    Element, MENU_TRIES, find, matches_any, nav_entry, not_confirmed, panel_open, plain, poll_for,
    press, shown, wait_for, wait_for_panel,
};
use crate::reply::{ToolError, ToolResult};

const SQUAD_SCREEN: &str = "SquadScreen";
const CANDIDATES_TOOL: &str = "YouthReportSiteYouthCandidatesTool";
const MENU: &str = "FloatingElement";
const YOUTH_TAB_KEY: [&str; 1] = ["camadas jovens"];
const CANDIDATES_KEY: [&str; 1] = ["candidatos da formação"];
const STEP: &str = "youth candidates";

/// Open the youth candidates page and return its root path.
fn open_candidates() -> Result<String, ToolError> {
    if !panel_open(CANDIDATES_TOOL)? && !open_by_event(SQUAD_SCREEN, CANDIDATES_TOOL)? {
        bridge::open_tab(Some(SQUAD_SCREEN))?;
        wait_for_panel(STEP, SQUAD_SCREEN)?;
        let tab = wait_for(STEP, "the Camadas Jovens tab on the squad screen", || {
            nav_entry(&YOUTH_TAB_KEY)
        })?;
        press(&tab)?;
        let entry = poll_for(MENU_TRIES, || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            let level = format!("{}/{}", menu.path, menu.children.saturating_sub(1));
            Ok(
                shown(json!({ "type": "SIText", "under": level, "limit": 30 }))?
                    .into_iter()
                    .find(|el| plain(el).is_some_and(|t| matches_any(&t, &CANDIDATES_KEY))),
            )
        })?
        .ok_or_else(|| {
            not_confirmed(
                STEP,
                "the Camadas Jovens menu shows no youth candidates entry",
            )
        })?;
        press(&entry)?;
        wait_for_panel(STEP, CANDIDATES_TOOL)?;
    }
    find(json!({ "name": CANDIDATES_TOOL, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(STEP, "the youth candidates page is open but not found"))
}

/// Keep the grade on the scale FM displayed; an ungraded row is not a letter grade.
fn preview_grade(text: &str) -> Value {
    if let Ok(grade) = text.parse::<u32>() {
        return json!(grade);
    }
    match text.as_bytes() {
        [b'A'..=b'F'] | [b'A'..=b'F', b'+' | b'-'] => json!(text),
        _ => Value::Null,
    }
}

/// Parse the page's shown texts, in tree order, into the reply.
pub(crate) fn parse_candidates(texts: &[Element]) -> Value {
    let mut verdict = None;
    let mut verdict_text = None;
    let mut preview_title = None;
    let mut preview: Vec<Value> = Vec::new();
    let mut candidates: Vec<String> = Vec::new();
    let mut facilities: Vec<Value> = Vec::new();
    let mut youth_teams: Vec<Value> = Vec::new();
    let mut recommended = None;
    let mut pending_facility: Option<String> = None;
    let mut pending_level: Option<String> = None;
    let mut after_recommendations = false;

    for el in texts {
        let Some(text) = plain(el) else { continue };
        let first = el.ancestors.first().map(String::as_str);
        let name = el.name.as_deref();
        if el.under("youth candidates") && first == Some("Title") {
            verdict = Some(text);
        } else if el.under("youth candidates") && first == Some("Preview") {
            verdict_text = Some(text);
        } else if el.under("PreviewState") && first == Some("Title") {
            preview_title = Some(text);
        } else if first == Some("position") {
            preview.push(json!({ "position": text }));
        } else if first == Some("competition") {
            if let Some(row) = preview.last_mut() {
                row["comment"] = json!(text);
            }
        } else if name == Some("grade-text") {
            if let Some(row) = preview.last_mut() {
                row["grade"] = preview_grade(&text);
            }
        } else if name.is_none() && first == Some("View") && !preview.is_empty() {
            if let Some(row) = preview.last_mut()
                && row.get("prospects").is_none()
            {
                row["prospects"] = json!(text.parse::<u32>().ok());
            }
        } else if first == Some("name-container") {
            pending_facility = Some(text);
        } else if first == Some("border-setter") && name == Some("description") {
            if let Some(facility) = pending_facility.take() {
                facilities.push(json!({ "facility": facility, "rating": text }));
            }
        } else if el.under("YouthSquad") {
            match pending_level.take() {
                None => pending_level = Some(text),
                Some(level) => youth_teams.push(json!({ "team": text, "level": level })),
            }
        } else if labels::is_label(&text, &["Recomendações da equipa técnica"]) {
            after_recommendations = true;
        } else if after_recommendations {
            recommended = Some(text);
            after_recommendations = false;
        } else if !el.under("NationLink")
            && el.text.as_deref().is_some_and(|raw| raw.contains("<link="))
            && !candidates.contains(&text)
        {
            // Nation cells and player cells can both bind primary-text with the same link index.
            // Exclude the nation by structure; player links need not have a named parent.
            candidates.push(text);
        }
    }

    let stage = if !candidates.is_empty() {
        "candidates"
    } else if preview_title.is_some() {
        "preview"
    } else {
        "unknown"
    };
    json!({
        "stage": stage,
        "verdict": verdict,
        "verdict_text": verdict_text,
        "preview_title": preview_title,
        "preview": preview,
        "candidates": candidates,
        "facilities": facilities,
        "youth_teams": youth_teams,
        "staff_recommendations": recommended,
    })
}

/// The `game_youth_candidates_read` tool: open the youth candidates page and read the intake
/// preview or, from the intake day, the candidates.
pub fn youth_candidates_read(_arguments: &Value) -> ToolResult {
    let root = open_candidates()?;
    let texts = wait_for(STEP, "the youth candidates page binding", || {
        let texts = shown(json!({ "type": "SIText", "under": root, "limit": 200 }))?;
        Ok((texts.len() > 3).then_some(texts))
    })?;
    let mut reply = parse_candidates(&texts);
    reply["note"] = json!(match reply["stage"].as_str() {
        Some("candidates") => {
            "Act on a candidate with game_player_action (player: his name), e.g. to offer him a youth contract or release him."
        }
        _ =>
            "The intake has not arrived yet: this is the preview. The candidates appear here on the intake day.",
    });
    Ok(reply)
}

#[cfg(test)]
mod tests {
    mod bug_history;

    use super::*;

    fn text(name: Option<&str>, content: &str, ancestors: &[&str]) -> Element {
        Element::parse(&json!({
            "path": "0/6/0/1",
            "name": name,
            "text": content,
            "shown": true,
            "ancestors": ancestors,
        }))
    }

    #[test]
    fn the_preview_reads_verdict_rows_facilities_and_teams() {
        let texts = vec![
            text(None, "Estádio", &["name-container", "container", "stadium"]),
            text(
                Some("description"),
                "Imaculado",
                &["border-setter", "bg-style-setter"],
            ),
            text(
                Some("text"),
                "Abaixo da Média",
                &["YouthSquad", "YouthTeam"],
            ),
            text(Some("text"), "Houston 2", &["YouthSquad", "YouthTeam"]),
            text(
                Some("text"),
                "Recomendações da equipa técnica",
                &["Frame", "Frame"],
            ),
            text(Some("text"), "17 jogadores", &["Frame", "Frame"]),
            text(
                Some("text"),
                "Fornada excelente",
                &["Title", "youth candidates"],
            ),
            text(
                None,
                "Um excelente grupo.",
                &["Preview", "youth candidates"],
            ),
            text(
                Some("text"),
                "Antevisão das Camadas Jovens de 2027",
                &["Title", "Frame", "PreviewState"],
            ),
            text(
                Some("text"),
                "Guarda-redes",
                &["position", "content", "View"],
            ),
            text(
                Some("text"),
                "Temos alguns guarda-redes.",
                &["competition", "content", "View"],
            ),
            text(None, "4", &["View", "unity-content-container"]),
            text(
                Some("grade-text"),
                "19",
                &["View", "unity-content-container"],
            ),
        ];
        let reply = parse_candidates(&texts);
        assert_eq!(reply["stage"], json!("preview"));
        assert_eq!(reply["verdict"], json!("Fornada excelente"));
        assert_eq!(
            reply["preview"],
            json!([{ "position": "Guarda-redes", "comment": "Temos alguns guarda-redes.", "prospects": 4, "grade": 19 }])
        );
        assert_eq!(
            reply["facilities"],
            json!([{ "facility": "Estádio", "rating": "Imaculado" }])
        );
        assert_eq!(
            reply["youth_teams"],
            json!([{ "team": "Houston 2", "level": "Abaixo da Média" }])
        );
        assert_eq!(reply["staff_recommendations"], json!("17 jogadores"));
    }

    fn preview_row(position: &str, grade: &str) -> Value {
        let reply = parse_candidates(&[
            text(Some("text"), position, &["position", "content", "View"]),
            text(None, "3", &["View", "unity-content-container"]),
            text(
                Some("grade-text"),
                grade,
                &["View", "unity-content-container"],
            ),
        ]);
        reply["preview"][0].clone()
    }

    #[test]
    fn portuguese_preview_grades_remain_numbers() {
        for grade in 1_u32..=20 {
            let row = preview_row("Centrais", &grade.to_string());
            assert_eq!(
                row,
                json!({ "position": "Centrais", "prospects": 3, "grade": grade })
            );
        }
    }

    #[test]
    fn english_preview_keeps_letter_grades_and_their_modifiers() {
        for grade in ["A", "B", "C", "D", "E", "F", "A+", "B-"] {
            let row = preview_row("Centre-Backs", grade);
            assert_eq!(
                row,
                json!({ "position": "Centre-Backs", "prospects": 3, "grade": grade })
            );
        }
    }

    #[test]
    fn unknown_preview_grades_remain_null() {
        for unknown in ["—", "N/A", "Unknown", "AB", "A++", "3 prospects"] {
            assert_eq!(
                preview_row("Centre-Backs", unknown).get("grade"),
                Some(&Value::Null)
            );
        }
    }

    #[test]
    fn intake_day_returns_the_sixteen_players_not_their_nationalities() {
        // Names and first-seen country order from #206; SIText elements model the two cells.
        let players = [
            ("Adam Carter", 0),
            ("Jacob Jones", 0),
            ("Tommy Longstaff", 0),
            ("Shudai Takamine", 0),
            ("Luke Bowles", 1),
            ("Charlie Acton", 2),
            ("Raddy Mvouama-Makouana", 0),
            ("Richard Hylton", 0),
            ("Thomas Devine", 3),
            ("René Roche", 0),
            ("Jiří Lužný", 4),
            ("Jake Angus", 0),
            ("Sam Avraam", 0),
            ("Kingsley Antwi", 0),
            ("Shaquille Williams", 0),
            ("Jared Lee", 0),
        ];
        for countries in [
            [
                "Inglaterra",
                "País de Gales",
                "Austrália",
                "Irlanda do Norte",
                "Chéquia",
            ],
            [
                "England",
                "Wales",
                "Australia",
                "Northern Ireland",
                "Czechia",
            ],
        ] {
            let mut cells = Vec::new();
            for (name, country) in players {
                for (value, ancestor) in [
                    (name, "player-name-button-template"),
                    (countries[country], "NationLink"),
                ] {
                    cells.push(text(
                        Some("primary-text"),
                        &format!("<link=\"0\">{value}</link>"),
                        &["content-container", ancestor, "View"],
                    ));
                }
            }
            let reply = parse_candidates(&cells);
            assert_eq!(reply["stage"], json!("candidates"));
            assert_eq!(reply["candidates"], json!(players.map(|(name, _)| name)));
        }
    }

    #[test]
    fn a_nation_link_cannot_set_the_stage_or_shadow_a_player_with_the_same_name() {
        let nation = text(
            Some("primary-text"),
            "<link=\"0\">Jordan</link>",
            &["NationLink"],
        );
        let player = text(None, "<link=\"0\">Jordan</link>", &["View"]);
        let reply = parse_candidates(std::slice::from_ref(&nation));
        assert_eq!(reply["stage"], json!("unknown"));
        assert_eq!(reply["candidates"], json!([]));
        assert_eq!(
            parse_candidates(&[nation, player])["candidates"],
            json!(["Jordan"])
        );
    }

    #[test]
    fn player_links_make_it_the_candidates_stage() {
        let texts = vec![
            text(None, "<link=\"0\">João Silva</link>", &["View"]),
            text(None, "<link=\"0\">João Silva</link>", &["View"]),
            text(None, "<link=\"0\">Rui Costa</link>", &["View"]),
        ];
        let reply = parse_candidates(&texts);
        assert_eq!(reply["stage"], json!("candidates"));
        assert_eq!(reply["candidates"], json!(["João Silva", "Rui Costa"]));
    }
}
