//! The opposition report: Tácticas -> Adversário -> "Relatório sobre os Oponentes", the
//! `TeamReportSite` on the next opponent.
//!
//! Its overview is parsed into the next match, the opposing manager's style, the notable
//! players, the news, a summary and the performance radars. Its other tabs (formation, goals,
//! set pieces, team and squad depth analyses) are returned as their texts in order.

use serde_json::{Map, Value, json};

use crate::game::labels;
use crate::game::ui::{
    Element, MENU_TRIES, READ_BACK_TRIES, find, nav_entry, not_confirmed, panel_open, plain,
    poll_for, press, settled, shown, wait_for, wait_for_panel,
};
use crate::reply::{ToolError, ToolResult};

const TACTIC_TOOL: &str = "TacticalPlannerTool";
const TEAM_REPORT: &str = "TeamReportSite";
const MENU: &str = "FloatingElement";
const SECONDARY_NAV: &str = "SecondaryNavigationBarTabs";
const SECONDARY_DROPDOWN: &str = "SecondaryTabDropdownButton";
/// Fixed 6-tab bar on `TacticalPlannerTool`: Overview (0), Set Pieces (1), Penalties (2),
/// Opposition dropdown (3), Tactical Feedback (4), Data Hub (5).
const TACTICS_BAR_TAB_COUNT: usize = 6;
const DATA_HUB_TAB_INDEX: usize = 5;
/// Fixed 3-entry menu under `TacticalPlannerTool`'s Opposition dropdown: Opposition (0),
/// Opposition Report (1), Team Report Priorities (2).
const OPPOSITION_MENU_COUNT: usize = 3;
const OPPOSITION_REPORT_MENU_INDEX: usize = 1;
/// Mapped `label_ids.rs` keys used only if a screen shows an unexpected tab or menu count.
const OPPONENT_TAB_KEY: [&str; 1] = ["adversário"];
const REPORT_ENTRY_KEY: [&str; 1] = ["relatório sobre os oponentes"];
const DATA_HUB_KEY: [&str; 1] = ["central de dados"];
const TAB_TITLE: &str = "navigation-tab-title-text";
const DATA_HUB: &str = "Data Hub";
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

/// Open `TacticalPlannerTool` via `OpenPrimaryTabEvent` and return the path of its
/// `SecondaryNavigationBarTabs`.
fn ensure_tactics_bar() -> Result<String, ToolError> {
    if !panel_open(TACTIC_TOOL)? {
        crate::game::bridge::open_tab(Some(TACTIC_TOOL))?;
        wait_for_panel(STEP, TACTIC_TOOL)?;
    }
    wait_for(STEP, "the tactics secondary bar showing", || {
        Ok(shown(json!({ "name": SECONDARY_NAV, "limit": 5 }))?
            .into_iter()
            .next()
            .map(|el| el.path))
    })
}

/// Pick the Data Hub tab inside `TacticalPlannerTool`'s `SecondaryNavigationBarTabs`:
/// structurally slot 5 of the 6-tab bar, with mapped `label_ids.rs` fallback if the bar layout
/// differs.
fn pick_data_hub_tab(tabs: &[Element]) -> Option<&Element> {
    if tabs.len() == TACTICS_BAR_TAB_COUNT {
        return tabs.get(DATA_HUB_TAB_INDEX);
    }
    tabs.iter()
        .find(|el| plain(el).is_some_and(|t| labels::is_label(&t, &DATA_HUB_KEY)))
}

/// Pick the Opposition Report `NavEntry` inside the Adversário dropdown menu: structurally slot 1
/// of the 3-entry menu, with mapped `label_ids.rs` fallback if the entry count differs.
fn pick_opposition_report_entry(entries: &[Element]) -> Option<&Element> {
    if entries.len() == OPPOSITION_MENU_COUNT {
        return entries.get(OPPOSITION_REPORT_MENU_INDEX);
    }
    entries
        .iter()
        .find(|el| plain(el).is_some_and(|t| labels::is_label(&t, &REPORT_ENTRY_KEY)))
}

/// Open the Data Hub (`TacticalPlannerTool` -> Data Hub), the analysts' report on the club itself.
fn open_data_hub() -> Result<String, ToolError> {
    if !panel_open(DATA_HUB)? {
        let bar = ensure_tactics_bar()?;
        let tab = wait_for(STEP, "the Data Hub tab showing", || {
            let tabs = shown(json!({ "type": "SIText", "under": bar, "limit": 40 }))?;
            Ok(pick_data_hub_tab(&tabs).cloned())
        })?;
        press(&tab)?;
        // On narrow/tiled windows, slot 5 is the `Mais`/`More` overflow dropdown rather than
        // Data Hub itself: if a `FloatingElement` menu opens instead of `Data Hub`, pick the
        // Data Hub entry inside it.
        if !panel_open(DATA_HUB)?
            && let Some(menu) = poll_for(MENU_TRIES, || {
                Ok(find(json!({ "name": MENU, "limit": 4 }))?
                    .into_iter()
                    .find(|el| el.shown)
                    .map(|el| el.path))
            })?
            && let Some(entry) = shown(json!({ "type": "SIText", "under": menu, "limit": 30 }))?
                .into_iter()
                .find(|el| plain(el).is_some_and(|t| labels::is_label(&t, &DATA_HUB_KEY)))
        {
            press(&entry)?;
        }
        wait_for_panel(STEP, DATA_HUB)?;
    }
    find(json!({ "name": DATA_HUB, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(STEP, "the Data Hub is open but not found"))
}

/// Open the opposition report (`TacticalPlannerTool` -> unique `SecondaryTabDropdownButton` ->
/// Opposition Report `NavEntry`) and return its root path.
fn open_report() -> Result<String, ToolError> {
    if !panel_open(TEAM_REPORT)? {
        let bar = ensure_tactics_bar()?;
        let dropdowns = shown(json!({ "name": SECONDARY_DROPDOWN, "under": bar, "limit": 10 }))?;
        let tab = if dropdowns.len() == 1 {
            dropdowns.into_iter().next().unwrap()
        } else {
            wait_for(STEP, "the opposition tab showing", || {
                nav_entry(&OPPONENT_TAB_KEY)
            })?
        };
        press(&tab)?;
        let entry = poll_for(MENU_TRIES, || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            let level = format!("{}/{}", menu.path, menu.children.saturating_sub(1));
            let entries = shown(json!({ "name": "NavEntry", "under": level, "limit": 20 }))?;
            if let Some(hit) = pick_opposition_report_entry(&entries) {
                return Ok(Some(hit.clone()));
            }
            let texts = shown(json!({ "type": "SIText", "under": level, "limit": 30 }))?;
            Ok(pick_opposition_report_entry(&texts).cloned())
        })?
        .ok_or_else(|| not_confirmed(STEP, "the opposition menu shows no opposition report"))?;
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
            let value = next
                .filter(|v| !is_manager_label(v) && !labels::is_label(v, &["Jogadores notáveis"]));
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
        } else if el.under("MatchSummaryFrame") && !labels::is_label(text, &["Resumo"]) {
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
        if labels::is_label(text, &["Sumário"]) {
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

    #[test]
    fn tactics_bar_and_opposition_menu_pick_by_structure_with_label_fallback() {
        let tabs: Vec<Element> = [
            "Aperçu",
            "CPA",
            "Penaltys",
            "Adversaire",
            "Retours",
            "Centre de données",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, label)| {
            Element::parse(&json!({
                "path": format!("0/bar/{i}"),
                "type": "SIText",
                "text": label,
                "shown": true,
            }))
        })
        .collect();
        assert_eq!(pick_data_hub_tab(&tabs).unwrap().path, "0/bar/5");

        let short_bar = vec![
            Element::parse(
                &json!({"path": "0/bar/0", "type": "SIText", "text": "Visão Geral", "shown": true}),
            ),
            Element::parse(
                &json!({"path": "0/bar/1", "type": "SIText", "text": "Central de Dados", "shown": true}),
            ),
        ];
        assert_eq!(pick_data_hub_tab(&short_bar).unwrap().path, "0/bar/1");

        let menu: Vec<Element> = ["Adversaire", "Rapport sur l'adversaire", "Priorités"]
            .into_iter()
            .enumerate()
            .map(|(i, label)| {
                Element::parse(&json!({
                    "path": format!("0/menu/{i}"),
                    "name": "NavEntry",
                    "text": label,
                    "shown": true,
                }))
            })
            .collect();
        assert_eq!(
            pick_opposition_report_entry(&menu).unwrap().path,
            "0/menu/1"
        );
    }
}
