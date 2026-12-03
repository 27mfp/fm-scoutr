//! The opposition report: Tácticas -> Adversário -> "Relatório sobre os Oponentes", the
//! `TeamReportSite` on the next opponent.
//!
//! Its overview is parsed into the next match, the opposing manager's style, the notable
//! players, the news, a summary and the performance radars. Its other tabs (formation, goals,
//! set pieces, team and squad depth analyses) are returned as their texts in order.

use serde_json::{Map, Value, json};

use crate::game::labels;
use crate::game::ui::{
    Element, MENU_TRIES, READ_BACK_TRIES, find, matches_any, nav_entry, not_confirmed, panel_open,
    plain, poll_for, press, settled, shown, wait_for, wait_for_panel,
};
use crate::reply::{ToolError, ToolResult};

const TEAM_REPORT: &str = "TeamReportSite";
const MENU: &str = "FloatingElement";
const TACTICS_MENU_LABELS: [&str; 2] = ["tácticas", "tactics"];
const OPPONENT_TAB_LABELS: [&str; 2] = ["adversário", "opposition"];
const REPORT_ENTRY_LABELS: [&str; 2] = ["relatório sobre os oponentes", "opposition report"];
const TAB_TITLE: &str = "navigation-tab-title-text";
const DATA_HUB: &str = "Data Hub";
const DATA_HUB_LABELS: [&str; 2] = ["central de dados", "data hub"];
const STEP: &str = "opposition report";

/// The opposing manager's labels on the overview, each with the fixed key its value is reported
/// under; each label is followed by its value, unless the value is not text (the reputation's
/// stars). The key never depends on the client's language. A label that is none of these is not
/// read as a manager entry at all.
const MANAGER_LABELS: [(&str, &str); 7] = [
    ("reputation", "Reputação"),
    ("days_in_charge", "Dias no comando"),
    ("win_percentage", "% vitórias"),
    ("preferred_formation", "Formação pref."),
    ("mentality", "Mentalidade de Jogo"),
    ("pressing", "Tipo de Pressão"),
    ("marking", "Tipo de Marcação"),
];

/// The fixed key of a manager label as the game shows it in any language.
fn manager_key(text: &str) -> Option<&'static str> {
    MANAGER_LABELS
        .iter()
        .find(|(_, label)| labels::is_label(text, &[label]))
        .map(|(key, _)| *key)
}

/// Show the tactics bar (Adversário, Central de Dados…) and return its entry labelled one of
/// `labels`. The team selection screen shows that bar itself, with no main menu above it;
/// elsewhere the main menu's TÁCTICAS tab brings it.
fn tactics_bar_entry(labels: &[&str]) -> Result<Element, ToolError> {
    if let Some(entry) = nav_entry(labels)? {
        return Ok(entry);
    }
    // The match-day team selection shows neither that bar nor the main menu: step out to the
    // portal first.
    if shown(json!({ "name": "NavigationTabPortalBindingVariables", "limit": 3 }))?.is_empty() {
        crate::game::bridge::open_tab(Some("PortalScreen"))?;
        wait_for_panel(STEP, "PortalScreen")?;
    }
    let tactics = wait_for(STEP, "the TÁCTICAS menu tab", || {
        for label in labels::localized(&TACTICS_MENU_LABELS) {
            if let Some(tab) = shown(json!({ "type": "SIText", "text": &label, "limit": 20 }))?
                .into_iter()
                .find(|el| {
                    el.under("NavigationTabPortalBindingVariables")
                        && plain(el).is_some_and(|t| matches_any(&t, &TACTICS_MENU_LABELS))
                })
            {
                return Ok(Some(tab));
            }
        }
        Ok(None)
    })?;
    press(&tactics)?;
    wait_for(STEP, "the tactics bar showing", || nav_entry(labels))
}

/// Open the Data Hub (Tácticas -> Central de Dados), the analysts' report on the club itself.
fn open_data_hub() -> Result<String, ToolError> {
    if !panel_open(DATA_HUB)? {
        let tab = tactics_bar_entry(&DATA_HUB_LABELS)?;
        press(&tab)?;
        wait_for_panel(STEP, DATA_HUB)?;
    }
    find(json!({ "name": DATA_HUB, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(STEP, "the Data Hub is open but not found"))
}

/// Open the opposition report and return its root path.
fn open_report() -> Result<String, ToolError> {
    if !panel_open(TEAM_REPORT)? {
        let tab = tactics_bar_entry(&OPPONENT_TAB_LABELS)?;
        press(&tab)?;
        let entry = poll_for(MENU_TRIES, || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            Ok(
                shown(json!({ "type": "SIText", "under": menu.path, "limit": 30 }))?
                    .into_iter()
                    .find(|el| plain(el).is_some_and(|t| matches_any(&t, &REPORT_ENTRY_LABELS))),
            )
        })?
        .ok_or_else(|| not_confirmed(STEP, "the Adversário menu shows no opposition report"))?;
        press(&entry)?;
        wait_for_panel(STEP, TEAM_REPORT)?;
    }
    find(json!({ "name": TEAM_REPORT, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(STEP, "the opposition report is open but not found"))
}

/// The report's tabs, by title.
fn tabs(root: &str) -> Result<Vec<(String, Element)>, ToolError> {
    Ok(
        shown(json!({ "name": TAB_TITLE, "under": root, "limit": 20 }))?
            .into_iter()
            .filter(|el| el.under("TabButtons"))
            .filter_map(|el| plain(&el).map(|title| (title, el)))
            .collect(),
    )
}

/// Parse the overview's shown texts, in tree order.
pub(crate) fn parse_overview(texts: &[Element]) -> Value {
    let plain_texts: Vec<(String, &Element)> = texts
        .iter()
        .filter_map(|el| plain(el).map(|t| (t, el)))
        .collect();
    let is_manager_label = |text: &str| manager_key(text).is_some();

    let mut manager = Map::new();
    let mut manager_name = None;
    let mut notable: Vec<Value> = Vec::new();
    let mut next_match = Map::new();
    let mut news: Vec<String> = Vec::new();
    let mut summary = None;
    let mut radars: Vec<Value> = Vec::new();
    let mut radar_stats = Map::new();
    let mut radar_scope = None;
    let mut radar_verdict = None;
    let mut pending_value: Option<String> = None;

    for (i, (text, el)) in plain_texts.iter().enumerate() {
        let next = plain_texts.get(i + 1).map(|(t, _)| t.as_str());
        let name = el.name.as_deref();
        if let Some(key) = manager_key(text) {
            let value = next.filter(|v| {
                !is_manager_label(v)
                    && !labels::is_label(v, &["Jogadores notáveis", "Notable Players"])
            });
            manager.insert(key.into(), json!(value));
        } else if manager_name.is_none()
            && name == Some("primary-text")
            && el.ancestors.iter().any(|a| a.contains("type-player"))
        {
            manager_name = Some(text.clone());
        } else if el.under("NotablePlayerProfile")
            && el.ancestors.first().is_some_and(|a| a.ends_with("-1"))
        {
            notable.push(json!({ "player": text }));
        } else if el.under("TeamNameContent") {
            // The opponent's name, then his league standing.
            let key = if next_match.contains_key("opponent") {
                "standing"
            } else {
                "opponent"
            };
            next_match.entry(key).or_insert(json!(text));
        } else if el.under("NewsRow") {
            news.push(text.clone());
        } else if el.under("MatchSummaryFrame") && !labels::is_label(text, &["Resumo", "Summary"]) {
            summary = Some(text.clone());
        } else if el.under("MatchInfoFrame") || el.under("DateTimeContent") {
            for (key, label) in [("competition", "Competição"), ("venue", "Local")] {
                if labels::is_label(text, &[label]) {
                    next_match.insert(key.into(), json!(next));
                }
            }
            if el.under("DateTimeContent") && text.chars().next().is_some_and(char::is_numeric) {
                let key = if text.contains(':') { "time" } else { "date" };
                next_match.insert(key.into(), json!(text));
            }
        } else if name == Some("Value") {
            pending_value = Some(text.clone());
        } else if name == Some("Label") && el.under("BindingRoot") {
            if let Some(value) = pending_value.take() {
                radar_stats.insert(text.clone(), json!(value));
            }
        } else if name == Some("Label") && el.under("HasPerformanceValue") {
            radar_verdict = Some(text.clone());
        } else if name.is_none() && el.under("radar-content") {
            radar_scope = Some(text.clone());
        } else if name == Some("title-text") && !radar_stats.is_empty() {
            radars.push(json!({
                "title": text,
                "scope": radar_scope.take(),
                "verdict": radar_verdict.take(),
                "stats": Value::Object(std::mem::take(&mut radar_stats)),
            }));
        }
    }
    // A notable player's stat: the label and value right after his name.
    for (i, (text, el)) in plain_texts.iter().enumerate() {
        if !el.under("NotablePlayerProfile")
            || !el.ancestors.first().is_some_and(|a| a.ends_with("-1"))
        {
            continue;
        }
        let position = i
            .checked_sub(1)
            .and_then(|j| plain_texts.get(j))
            .map(|(t, _)| t.clone());
        let stat = plain_texts.get(i + 1).map(|(t, _)| t.clone());
        let value = plain_texts.get(i + 2).map(|(t, _)| t.clone());
        if let Some(entry) = notable.iter_mut().find(|p| p["player"] == json!(text)) {
            entry["position"] = json!(position);
            entry["stat"] = json!(stat);
            entry["value"] = json!(value);
        }
    }
    if let Some(name) = manager_name {
        manager.insert("name".into(), json!(name));
    }
    json!({
        "next_match": Value::Object(next_match),
        "manager": Value::Object(manager),
        "notable_players": notable,
        "news": news,
        "summary": summary,
        "radars": radars,
    })
}

/// Read one tab of a report (`root`): the first tab through `parse_first`, any other as its
/// texts in order. The reply carries the tab's title and every tab's.
fn read_tab(
    root: &str,
    want_tab: Option<&str>,
    parse_first: fn(&[Element]) -> Value,
) -> ToolResult {
    let tab_list = wait_for(STEP, "the report's tabs binding", || {
        let tabs = tabs(root)?;
        Ok((!tabs.is_empty()).then_some(tabs))
    })?;
    let titles: Vec<String> = tab_list.iter().map(|(t, _)| t.clone()).collect();
    let chosen = match want_tab {
        None => tab_list.first().cloned(),
        Some(want) => {
            let want = want.to_lowercase();
            tab_list
                .iter()
                .find(|(t, _)| t.to_lowercase() == want)
                .or_else(|| {
                    tab_list
                        .iter()
                        .find(|(t, _)| t.to_lowercase().contains(&want))
                })
                .cloned()
        }
    };
    let Some((title, tab)) = chosen else {
        return Err(ToolError::invalid(
            format!("no report tab matching {want_tab:?}"),
            "Pass tab as one of the listed titles.",
        )
        .with_details(json!({ "tabs": titles })));
    };
    let read = || -> Result<Vec<Element>, ToolError> {
        shown(json!({ "type": "SIText", "under": root, "limit": 200 }))
    };
    let labels = |texts: &[Element]| -> Vec<String> { texts.iter().filter_map(plain).collect() };
    let before = labels(&read()?);
    press(&tab)?;
    // A tab binds its content over a few frames: wait for the texts to change from the tab
    // shown before (unless it was this one), then for them to settle.
    let _ = poll_for(READ_BACK_TRIES, || {
        let now = labels(&read()?);
        Ok((now != before && now.len() > titles.len() + 3).then_some(()))
    })?;
    let texts = settled(READ_BACK_TRIES, read)?;
    let mut reply = if Some(&title) == titles.first() {
        parse_first(&texts)
    } else {
        let body: Vec<String> = texts
            .iter()
            .filter(|el| !el.under("TabButtons"))
            .filter_map(plain)
            .collect();
        json!({ "texts": body })
    };
    reply["tab"] = json!(title);
    reply["tabs"] = json!(titles);
    Ok(reply)
}

fn tab_arg(arguments: &Value) -> Option<&str> {
    arguments
        .get("tab")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// The `game_opposition_report_read` tool: open the report on the next opponent and read its
/// overview, or the texts of another tab.
pub fn opposition_report_read(arguments: &Value) -> ToolResult {
    let root = open_report()?;
    read_tab(&root, tab_arg(arguments), parse_overview)
}

/// The Data Hub's first tab, "Conclusões Importantes": the summary, the radars and the
/// analysts' highlight cards, each a title, a verdict and its comment.
pub(crate) fn parse_conclusions(texts: &[Element]) -> Value {
    let radars = parse_overview(texts)["radars"].clone();
    let mut summary = None;
    let mut highlights: Vec<Value> = Vec::new();
    let mut verdict: Option<String> = None;
    let plain_texts: Vec<(String, &Element)> = texts
        .iter()
        .filter_map(|el| plain(el).map(|t| (t, el)))
        .collect();
    for (i, (text, el)) in plain_texts.iter().enumerate() {
        let name = el.name.as_deref();
        if labels::is_label(text, &["Sumário", "Summary"]) {
            summary = plain_texts.get(i + 1).map(|(t, _)| t.clone());
        } else if name == Some("Label") && el.under("HasPerformanceValue") {
            verdict = Some(text.clone());
        } else if name == Some("title-text") {
            // A card's title follows its content: attach the verdict and comment gathered.
            if let Some(v) = verdict.take() {
                let comment = plain_texts[..i]
                    .iter()
                    .rev()
                    .take_while(|(_, e)| e.name.as_deref() != Some("title-text"))
                    .find(|(t, e)| e.name.as_deref() == Some("text") && t.len() > 30)
                    .map(|(t, _)| t.clone());
                highlights.push(json!({ "title": text, "verdict": v, "comment": comment }));
            }
        }
    }
    json!({ "summary": summary, "radars": radars, "highlights": highlights })
}

/// The `game_data_hub_read` tool: open the Data Hub on the club and read its key conclusions,
/// or the texts of another tab (last match, team and player analyses, formation, goals, set
/// pieces).
pub fn data_hub_read(arguments: &Value) -> ToolResult {
    let root = open_data_hub()?;
    read_tab(&root, tab_arg(arguments), parse_conclusions)
}

#[cfg(test)]
mod tests {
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
    fn the_overview_reads_manager_players_match_and_radars() {
        let texts = vec![
            text(
                Some("primary-text"),
                "Steve Ralston",
                &[
                    "frame",
                    "data_display-cell-combo_cell-default-type-player-icon",
                ],
            ),
            text(Some("text"), "Reputação", &["Frame"]),
            text(Some("text"), "Dias no comando", &["Frame"]),
            text(Some("text"), "Sem dados disponíveis", &["Frame"]),
            text(Some("text"), "Formação pref.", &["Frame"]),
            text(Some("text"), "4-2-3-1 MD MO Com Extremos", &["Frame"]),
            text(
                Some("text"),
                "Jogadores notáveis",
                &["Frame", "NotablePlayers"],
            ),
            text(
                Some("text"),
                "MO (E), PL (C)",
                &["data_display-cell-standard-small", "x", "Frame"],
            ),
            text(
                Some("text"),
                "Timo Werner",
                &[
                    "data_display-cell-standard-small-1",
                    "Frame",
                    "NotablePlayerProfile",
                ],
            ),
            text(Some("text"), "Mais Golos", &["Frame"]),
            text(Some("text"), "14", &["Frame"]),
            text(
                Some("text"),
                "Competição",
                &["Frame", "Frame", "MatchInfoFrame"],
            ),
            text(
                Some("text"),
                "MLS",
                &["data_display-cell-standard-regular-1", "Frame", "Frame"],
            ),
            text(Some("text"), "7 Nov 2026", &["Frame", "DateTimeContent"]),
            text(Some("text"), "18:00", &["Frame", "DateTimeContent"]),
            text(
                Some("text"),
                "San Jose",
                &["TeamNameContent", "TeamOverviewBlock", "MatchInfoFrame"],
            ),
            text(
                Some("text"),
                "15º na MLS",
                &["TeamNameContent", "TeamOverviewBlock", "MatchInfoFrame"],
            ),
            text(
                Some("text"),
                "Eduard Löwen inelegível",
                &["SIVisible_TextOnly", "NewsRow"],
            ),
            text(Some("text"), "Resumo", &["Frame", "MatchSummaryFrame"]),
            text(
                Some("text"),
                "Um jogo disputado.",
                &["Frame", "MatchSummaryFrame"],
            ),
            text(None, "MLS, Esta Época", &["Graph", "tile", "radar-content"]),
            text(Some("Value"), "85,0", &["BindingRoot", "Graph"]),
            text(Some("Label"), "% Passe", &["BindingRoot", "Graph"]),
            text(
                Some("Label"),
                "Desempenho abaixo do nível médio",
                &["BackgroundStyleSetter", "HasPerformanceValue"],
            ),
            text(
                Some("title-text"),
                "DESEMPENHO GLOBAL",
                &["unity-content-container"],
            ),
        ];
        let reply = parse_overview(&texts);
        assert_eq!(reply["manager"]["name"], json!("Steve Ralston"));
        assert_eq!(reply["manager"]["reputation"], json!(null));
        assert_eq!(
            reply["manager"]["days_in_charge"],
            json!("Sem dados disponíveis")
        );
        assert_eq!(
            reply["manager"]["preferred_formation"],
            json!("4-2-3-1 MD MO Com Extremos")
        );
        assert_eq!(
            reply["notable_players"],
            json!([{ "player": "Timo Werner", "position": "MO (E), PL (C)", "stat": "Mais Golos", "value": "14" }])
        );
        assert_eq!(reply["next_match"]["opponent"], json!("San Jose"));
        assert_eq!(reply["next_match"]["standing"], json!("15º na MLS"));
        assert_eq!(reply["next_match"]["competition"], json!("MLS"));
        assert_eq!(reply["next_match"]["date"], json!("7 Nov 2026"));
        assert_eq!(reply["next_match"]["time"], json!("18:00"));
        assert_eq!(reply["news"], json!(["Eduard Löwen inelegível"]));
        assert_eq!(reply["summary"], json!("Um jogo disputado."));
        assert_eq!(
            reply["radars"],
            json!([{ "title": "DESEMPENHO GLOBAL", "scope": "MLS, Esta Época", "verdict": "Desempenho abaixo do nível médio", "stats": { "% Passe": "85,0" } }])
        );
    }
}
