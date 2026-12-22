//! The opposition report: Tácticas -> Adversário -> "Relatório sobre os Oponentes", the
//! `TeamReportSite` on the next opponent.
//!
//! Its overview is parsed into the next match, the opposing manager's style, the notable
//! players, the news, a summary and the performance radars. Its other tabs (formation, goals,
//! set pieces, team and squad depth analyses) are returned as their texts in order.

use serde_json::{Map, Value, json};

use crate::game::ui::{
    Element, MENU_TRIES, READ_BACK_TRIES, find, nav_entry, not_confirmed, panel_open, plain,
    poll_for, press, settled, shown, wait_for, wait_for_panel,
};
use crate::game::visible_actions::{unavailable, unique, visible};
use crate::game::{bridge, labels};
use crate::reply::{ToolError, ToolResult};

#[cfg(test)]
mod opener_tests;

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

/// Pick the Data Hub submenu `NavEntry` inside the `FloatingElement` opened by clicking Data Hub
/// on FM27 (`Key Findings`, `Last Match`, `Team Analytics`, `Player Analytics`, `Formation
/// Analysis`, `Goal Analysis`, `Set Piece Analysis` — or localized equivalents). If a specific
/// `requested_tab` uniquely matches one entry label, pick it; otherwise pick slot 0
/// (`Key Findings` / `Conclusões Importantes`), which is language-neutral.
fn pick_data_hub_menu_entry(entries: &[Element], requested_tab: Option<&str>) -> Option<Element> {
    if let Some(wanted) = requested_tab.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = wanted.to_lowercase();
        let exact: Vec<&Element> = entries
            .iter()
            .filter(|el| plain(el).is_some_and(|t| t.to_lowercase() == lower))
            .collect();
        if exact.len() == 1 {
            return Some(exact[0].clone());
        }
        let partial: Vec<&Element> = entries
            .iter()
            .filter(|el| plain(el).is_some_and(|t| t.to_lowercase().contains(&lower)))
            .collect();
        if partial.len() == 1 {
            return Some(partial[0].clone());
        }
    }
    entries.first().cloned()
}

/// Find the deepest visible `FloatingElement` submenu entries (`NavEntry`, falling back to
/// `SIText`) currently open on screen.
fn poll_data_hub_menu_entries() -> Result<Option<(String, Vec<Element>)>, ToolError> {
    poll_for(MENU_TRIES, || {
        let Some(menu) = find(json!({ "name": MENU, "limit": 4 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        else {
            return Ok(None);
        };
        let level = format!("{}/{}", menu.path, menu.children.saturating_sub(1));
        let navs = shown(json!({ "name": "NavEntry", "under": level, "limit": 30 }))?;
        if !navs.is_empty() {
            return Ok(Some((menu.path, navs)));
        }
        let navs_all = shown(json!({ "name": "NavEntry", "under": menu.path, "limit": 30 }))?;
        if !navs_all.is_empty() {
            return Ok(Some((menu.path, navs_all)));
        }
        let texts = shown(json!({ "type": "SIText", "under": menu.path, "limit": 30 }))?;
        Ok((!texts.is_empty()).then_some((menu.path, texts)))
    })
}

/// Open the Data Hub (`TacticalPlannerTool` -> Data Hub), the analysts' report on the club itself.
/// On FM27 build 27314995+ (both EN and PT), pressing Data Hub on the tactics secondary bar opens
/// a 7-item `FloatingElement` submenu (`Key Findings` / `Conclusões Importantes`, etc.); pressing
/// an entry inside it opens the `"Data Hub"` panel (#423). Narrow windows may first open a
/// `More`/`Mais` overflow menu containing the Data Hub entry.
fn open_data_hub(requested_tab: Option<&str>) -> Result<String, ToolError> {
    if !panel_open(DATA_HUB)? {
        let bar = ensure_tactics_bar()?;
        let tab = wait_for(STEP, "the Data Hub tab showing", || {
            let tabs = shown(json!({ "type": "SIText", "under": bar, "limit": 40 }))?;
            Ok(pick_data_hub_tab(&tabs).cloned())
        })?;
        press(&tab)?;
        if !panel_open(DATA_HUB)?
            && let Some((menu_path, entries)) = poll_data_hub_menu_entries()?
        {
            // Narrow-window overflow menu (`Mais`/`More`) lists Data Hub itself first.
            let overflow_hit = entries
                .iter()
                .find(|el| plain(el).is_some_and(|t| labels::is_label(&t, &DATA_HUB_KEY)))
                .cloned();
            if let Some(entry) = overflow_hit {
                press(&entry)?;
                if !panel_open(DATA_HUB)?
                    && let Some((_, sub_entries)) = poll_data_hub_menu_entries()?
                    && let Some(sub) = pick_data_hub_menu_entry(&sub_entries, requested_tab)
                {
                    press(&sub)?;
                }
            } else if let Some(entry) = pick_data_hub_menu_entry(&entries, requested_tab) {
                let _ = menu_path;
                press(&entry)?;
            }
        }
        wait_for_panel(STEP, DATA_HUB)?;
    }
    let matches = find(json!({ "name": DATA_HUB, "limit": 5 }))?;
    matches
        .iter()
        .find(|el| el.shown)
        .or_else(|| matches.first())
        .map(|el| el.path.clone())
        .ok_or_else(|| not_confirmed(STEP, "the Data Hub is open but not found"))
}

/// Open the opposition report (`TacticalPlannerTool` -> unique `SecondaryTabDropdownButton` ->
/// Opposition Report `NavEntry`) and resolve the current visible root.
fn open_report() -> Result<Element, ToolError> {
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
    report_root()
}

/// A malformed second result must not disappear during Element::parse and
/// make the first one look unique. Require complete, distinct bindings.
fn report_bindings(name: &str, card: Option<&Element>) -> Result<Vec<Element>, ToolError> {
    let bad = || unavailable(format!("incomplete or malformed {name} lookup"));
    let mut query = Map::from_iter([
        ("name".into(), json!(name)),
        ("limit".into(), json!(super::ui::FIND_LIMIT)),
    ]);
    if let Some(card) = card {
        query.insert("under".into(), json!(card.path));
    }
    let reply = bridge::ui_find(query)?;
    if reply["complete"] != true {
        return Err(bad());
    }
    let mut paths = std::collections::BTreeSet::new();
    let mut visible = Vec::new();
    for m in reply["matches"].as_array().ok_or_else(bad)? {
        let path = m["path"].as_str().ok_or_else(bad)?;
        if path.trim().is_empty()
            || !paths.insert(path)
            || m["name"] != name
            || !m["shown"].is_boolean()
            || !m["enabled"].is_boolean()
            || !m["ancestors"]
                .as_array()
                .is_some_and(|xs| xs.iter().all(Value::is_string))
        {
            return Err(bad());
        }
        let el = Element::parse(m);
        if card.is_some_and(|root| !root.contains(&el)) {
            return Err(bad());
        }
        if el.shown {
            if name == TAB_TITLE
                && el.under("TabButtons")
                && (m["type"] != "SIText" || plain(&el).is_none())
            {
                return Err(bad());
            }
            visible.push(el);
        }
    }
    Ok(visible)
}

/// The open-panels list is not a unique element binding. A hidden copy can
/// precede the current card and even nested visible copies are ambiguous.
fn report_root() -> Result<Element, ToolError> {
    let root = unique(report_bindings(TEAM_REPORT, None)?, TEAM_REPORT)?;
    if !root.enabled || root.under("GenericModalDialog") || root.under("FloatingElement") {
        return Err(unavailable("TeamReportSite is not ready"));
    }
    Ok(root)
}

enum ReportRoot<'a> {
    Opposition(&'a Element),
    DataHub(&'a str),
}

impl ReportRoot<'_> {
    fn path(&self) -> &str {
        match self {
            Self::Opposition(root) => &root.path,
            Self::DataHub(path) => path,
        }
    }

    fn tabs(&self) -> Result<Vec<(String, Element)>, ToolError> {
        let titles = match self {
            Self::DataHub(path) => shown(json!({"name":TAB_TITLE,"under":path,"limit":20}))?,
            Self::Opposition(root) => report_bindings(TAB_TITLE, Some(root))?
                .into_iter()
                .filter(|n| !n.under("FloatingElement") && !n.under("GenericModalDialog"))
                .collect(),
        };
        Ok(titles
            .into_iter()
            .filter(|el| el.under("TabButtons"))
            .filter_map(|el| plain(&el).map(|title| (title, el)))
            .collect())
    }

    /// The bridge dispatch is path-based. Recheck the binding immediately
    /// before the press, then again before returning the resulting texts.
    fn verify(&self, tabs: &[(String, Element)]) -> Result<(), ToolError> {
        if let Self::Opposition(root) = self {
            let titles = self.tabs()?;
            let now = report_root()?;
            if now.path != root.path
                || now.ancestors != root.ancestors
                || titles.len() != tabs.len()
                || titles.iter().zip(tabs).any(|((label, a), (expected, b))| {
                    label != expected
                        || a.path != b.path
                        || a.ancestors != b.ancestors
                        || a.enabled != b.enabled
                })
            {
                return Err(unavailable("opposition report or tab bindings changed"));
            }
        }
        Ok(())
    }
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

/// The bridge bounds its ancestry depth. Deep leaves may omit the outer
/// owner, but a conflicting visible owner always means a transition.
fn verify_body(texts: &[Element], owner: &str) -> Result<(), ToolError> {
    let expected = format!("{owner}-Content");
    let mut owned = false;
    for n in texts {
        if n.under("TabButtons") || n.under("ReportHeader") || plain(n).is_none() {
            continue;
        }
        for id in &n.ancestors {
            if id == &expected {
                owned = true;
            } else if matches!(
                id.as_str(),
                "Overview-Content"
                    | "FormationAnalysis-Content"
                    | "GoalAnalysis-Content"
                    | "TeamAnalysis-Content"
                    | "SetPieceAnalysis-Content"
            ) {
                return Err(unavailable("opposition report has conflicting tab content"));
            }
        }
    }
    if !owned {
        return Err(unavailable("requested opposition report body is not ready"));
    }
    Ok(())
}

/// Read one tab of a report (`root`): the first tab through `parse_first`, any other as its
/// texts in order. The reply carries the tab's title and every tab's.
fn read_tab(
    root: ReportRoot<'_>,
    want_tab: Option<&str>,
    parse_first: fn(&[Element]) -> Value,
) -> ToolResult {
    let tab_list = wait_for(STEP, "the report's tabs binding", || {
        let tabs = root.tabs()?;
        Ok((!tabs.is_empty()).then_some(tabs))
    })?;
    let titles: Vec<String> = tab_list.iter().map(|(t, _)| t.clone()).collect();
    let guarded = matches!(root, ReportRoot::Opposition(_));
    let chosen = match want_tab {
        None => tab_list.first().cloned(),
        Some(want) => {
            let want = want.to_lowercase();
            let exact = titles.iter().any(|t| t.to_lowercase() == want);
            let mut candidates = tab_list.iter().filter(|(t, _)| {
                if exact {
                    t.to_lowercase() == want
                } else {
                    t.to_lowercase().contains(&want)
                }
            });
            let first = candidates.next();
            if guarded && candidates.next().is_some() {
                return Err(unavailable(
                    "ambiguous opposition report tab; pass its exact title",
                ));
            }
            first.cloned()
        }
    };
    let Some((title, tab)) = chosen else {
        return Err(ToolError::invalid(
            format!("no report tab matching {want_tab:?}"),
            "Pass tab as one of the listed titles.",
        )
        .with_details(json!({ "tabs": titles })));
    };
    // The first visible tab is not necessarily Overview if the header is
    // still binding. Identify it by the owner above the title, not by order.
    let owner = if guarded {
        let owner = tab
            .ancestors
            .windows(2)
            .find(|a| a[1] == "TabButtons")
            .map(|pair| pair[0].as_str())
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| unavailable("opposition report tab has no owner"))?;
        if want_tab.is_none() && owner != "Overview" {
            return Err(unavailable("opposition report Overview is not ready"));
        }
        Some(owner)
    } else {
        None
    };
    let read = || -> Result<Vec<Element>, ToolError> {
        let query = json!({ "type": "SIText", "under": root.path(), "limit": 200 });
        match root {
            ReportRoot::DataHub(_) => shown(query),
            ReportRoot::Opposition(card) => Ok(visible(query)?
                .into_iter()
                .filter(|n| {
                    card.contains(n)
                        && !n.under("FloatingElement")
                        && !n.under("GenericModalDialog")
                })
                .collect()),
        }
    };
    let labels = |texts: &[Element]| -> Vec<String> { texts.iter().filter_map(plain).collect() };
    let before = labels(&read()?);
    if guarded {
        let key = title.to_lowercase();
        if !tab.enabled || titles.iter().filter(|t| t.to_lowercase() == key).count() != 1 {
            return Err(unavailable("no unique enabled opposition report tab"));
        }
        root.verify(&tab_list)?;
        // The plugin can also reject a recycled path at dispatch time.
        bridge::request(
            "ui_press",
            Map::from_iter([
                ("path".into(), json!(tab.path)),
                ("expect".into(), json!(tab.text)),
                ("exact_text".into(), json!(tab.text)),
                ("expect_type".into(), json!("SIText")),
                ("under_named".into(), json!("TabButtons")),
                ("submit_event".into(), json!(false)),
            ]),
        )?;
    } else {
        press(&tab)?;
    }
    // A tab binds its content over a few frames: wait for the texts to change from the tab
    // shown before (unless it was this one), then for them to settle.
    let _ = poll_for(READ_BACK_TRIES, || {
        let now = labels(&read()?);
        Ok((now != before && now.len() > titles.len() + 3).then_some(()))
    })?;
    let texts = settled(READ_BACK_TRIES, read)?;
    if let Some(owner) = owner {
        // settled returns the last read on exhaustion; it is not proof of
        // stability unless the next snapshot still agrees.
        if read()? != texts {
            return Err(unavailable("opposition report body did not settle"));
        }
        verify_body(&texts, owner)?;
        root.verify(&tab_list)?;
    }
    let first = owner.map_or(Some(&title) == titles.first(), |id| id == "Overview");
    let mut reply = if first {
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
    read_tab(
        ReportRoot::Opposition(&root),
        tab_arg(arguments),
        parse_overview,
    )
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
    let tab = tab_arg(arguments);
    let root = open_data_hub(tab)?;
    read_tab(ReportRoot::DataHub(&root), tab, parse_conclusions)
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
