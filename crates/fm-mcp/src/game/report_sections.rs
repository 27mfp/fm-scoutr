//! Read the active, visible report; do not open another club, simulate scouting or infer
//! unrendered cells. Keep amounts, seasons and rates exactly as FM displays them.
use super::{
    ui::{self, Element},
    visible_actions::*,
};
use crate::reply::ToolResult;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

mod assist_analysis;
mod expected_tactical_style;
mod expected_tactics;
mod formation_analysis;
mod goal_timing;
mod overview;
mod position_analysis;
mod set_piece_analysis;
mod team_analysis;

const SECTIONS: &[(&str, &[&str])] = &[
    (
        "expected_xi",
        &[
            "ExpectedXI",
            "ExpectedLineup",
            "ExpectedTacticPlayers",
            "TeamReportExpectedTactic",
        ],
    ),
    (
        "tactical_style",
        &[
            "ExpectedTacticalStyle",
            "CoachingStyleString",
            "MostLikelyTacticalStyle",
            "TacticalStyle",
        ],
    ),
    ("formations", &["ExpectedFormations", "FormationAnalysis"]),
    ("goals_for", &["GoalAnalysisScoring", "GoalsScoredAnalysis"]),
    (
        "goals_against",
        &["GoalAnalysisConceding", "GoalsConcededAnalysis"],
    ),
    ("assists_for", &["AssistAnalysisScoring"]),
    ("assists_against", &["AssistAnalysisConceding"]),
    ("set_pieces", &["SetPieceAnalysis", "SetPiecesAnalysis"]),
];
fn anchored(n: &Element, ids: &[&str]) -> bool {
    ids.iter()
        .any(|id| n.name.as_deref() == Some(*id) || n.under(id))
}
fn content(n: &Element) -> Option<String> {
    (n.shown && !n.under("TabButtons") && !n.under("column-headers") && !n.under("FloatingElement"))
        .then(|| ui::plain(n))
        .flatten()
}
// Use the rendered hierarchy (including row wrapper paths) for identity. Never zip
// independent lists, reorder an XI by name, or attach one player's role to another.
fn row_nodes(root: &Element, nodes: &[Element]) -> R<Vec<Element>> {
    // The plugin omits unnamed ancestors and caps its name list. Never subtract an
    // ancestor-name index from a numeric path; get the actual rendered row paths.
    let names: std::collections::BTreeSet<_> = nodes
        .iter()
        .flat_map(|n| n.ancestors.iter())
        .filter(|id| id.ends_with("Row") || id.as_str() == "table-row" || id.as_str() == "row")
        .map(String::as_str)
        .collect();
    named(root, &names.into_iter().collect::<Vec<_>>())
}
fn owner<'a>(n: &Element, rows: &'a [Element]) -> Option<&'a str> {
    rows.iter()
        .filter(|r| r.contains(n))
        .max_by_key(|r| r.path.len())
        .map(|r| r.path.as_str())
}
fn grouped(nodes: &[Element], ids: &[&str], wrappers: &[Element]) -> Vec<Value> {
    let mut rows: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for n in nodes {
        let Some(value) = content(n).filter(|_| anchored(n, ids)) else {
            continue;
        };
        let key = owner(n, wrappers).unwrap_or(&n.path).to_owned();
        rows.entry(key)
            .or_default()
            .push(json!({"field":n.name,"value":value}));
    }
    rows.into_iter()
        .map(|(path, cells)| json!({"ui_path":path,"cells":cells}))
        .collect()
}
/// Keep raw, localized cells as evidence, but expose canonical XI fields when a
/// unique identity is present. Never pick between two names or roles in one row.
fn enrich_xi(record: &mut Value) {
    let Some(cells) = record["cells"].as_array() else {
        return;
    };
    let mut fields = Map::new();
    for (key, aliases) in [
        ("player", &["PlayerName", "Name", "primary-text"][..]),
        ("position", &["Position", "PositionName"][..]),
        ("role", &["Role", "PlayerRole"][..]),
        ("role_in_possession", &["InPossessionRole"][..]),
        ("role_out_of_possession", &["OutOfPossessionRole"][..]),
    ] {
        let values: Vec<_> = cells
            .iter()
            .filter(|c| c["field"].as_str().is_some_and(|f| aliases.contains(&f)))
            .collect();
        if values.len() == 1 {
            fields.insert(key.into(), values[0]["value"].clone());
        }
    }
    record["observed"] = Value::Object(fields);
}
fn report_for(ns: &[Element], rows: &[Element], include: impl Fn(&str) -> bool) -> Option<Value> {
    let mut out = Map::new();
    let mut missing = Vec::new();
    for (field, ids) in SECTIONS {
        if !include(field) {
            missing.push(*field);
            continue;
        }
        let mut records = grouped(ns, ids, rows);
        if *field == "expected_xi" {
            for r in &mut records {
                enrich_xi(r);
            }
        }
        if records.is_empty() {
            missing.push(*field);
        } else {
            out.insert(field.to_string(), json!(records));
        }
    }
    (!out.is_empty())
        .then(|| json!({"sections":out,"not_rendered":missing,"scope":"visible_report_only"}))
}
fn report(ns: &[Element], rows: &[Element]) -> Option<Value> {
    report_for(ns, rows, |_| true)
}

/// Only tab titles belonging to this report/card are navigation candidates, never a
/// matching heading in the body, sidebar, tooltip or overlaid menu. The repeated
/// navigation-tab templates have no unique ID; match their exact localized title.
fn read_tab_target(root: &Element, labels: &[&str]) -> R<Option<Element>> {
    let mut matches: Vec<_> = named(root, &["navigation-tab-title-text"])?
        .into_iter()
        .filter(|t| t.enabled && t.under("TabButtons") && !t.under("FloatingElement"))
        .filter(|t| ui::plain(t).is_some_and(|s| super::labels::is_label(&s, labels)))
        .collect();
    if matches.len() > 1 {
        return Err(unavailable(
            "multiple matching visible analysis/projection tabs; not navigating",
        ));
    }
    Ok(matches.pop())
}

/// If the initial data isn't bound, open at most one matching subtab. Require data
/// or a visible matching content owner after the click, not just a changed tab title.
/// Failures (truncation, ambiguity, bridge error) are *not* an empty snapshot.
fn open_read_tab(
    ids: &[&str],
    root: &Element,
    tab: &Element,
    before_press: impl FnOnce(&Element) -> R<()>,
    read: impl Fn(&Element) -> R<Option<Value>>,
) -> R<Option<Value>> {
    let same = panel(ids)?;
    if same.path != root.path || same.name != root.name {
        return Err(unavailable("report changed before selecting the tab"));
    }
    before_press(&same)?;
    let label = ui::plain(tab).ok_or_else(|| unavailable("tab has no visible title"))?;
    super::bridge::ui_press(&tab.path, Some(&label), false)?;
    ui::poll_for(ui::READ_BACK_TRIES, || {
        let Some(now) = maybe_panel(ids)? else {
            return Ok(None);
        };
        // A finance subcard may appear *inside* the same ClubFinancesCard.
        if (now.path != root.path || now.name != root.name) && !root.contains(&now) {
            return Err(unavailable(
                "report identity changed while its tab was binding",
            ));
        }
        read(&now)
    })
}

const GOAL: &str = "GoalAnalysis";
const GOAL_BODY: &str = "GoalAnalysis-Content";

fn inside_report_body(element: &Element) -> bool {
    ![
        "FloatingElement",
        "GenericModalDialog",
        "TabButtons",
        "ReportHeader",
    ]
    .iter()
    .any(|ancestor| element.under(ancestor))
}

fn visible_goal_evidence(root: &Element) -> R<bool> {
    if root.name.as_deref() != Some("TeamReportSite") {
        return Ok(false);
    }
    Ok(named(root, &[GOAL_BODY, "GoalsSection", "AssistsSection"])?
        .iter()
        .any(|element| {
            inside_report_body(element)
                && match element.name.as_deref() {
                    Some(GOAL_BODY) => true,
                    Some("GoalsSection" | "AssistsSection") => {
                        element.under(GOAL) && element.under("TabsContent")
                    }
                    _ => false,
                }
        }))
}

/// A rendered Goals/Assists body with no trustworthy selected marker may be
/// transitioning. Do not treat it as an overview or press another tab.
fn checked_goal_tab(root: &Element) -> R<Option<team_analysis::ActiveTab>> {
    let selected = team_analysis::active_tab(root, GOAL)?;
    if selected.is_none() && visible_goal_evidence(root)? {
        return Err(unavailable(
            "Goal Analysis content is visible without a confirmed selection; tab left unchanged",
        ));
    }
    Ok(selected)
}

fn check_opponent_fallback(root: &Element) -> R<()> {
    if checked_goal_tab(root)?.is_some() {
        return Err(unavailable(
            "Goal Analysis became selected before navigating; tab left unchanged",
        ));
    }
    Ok(())
}

fn verify_opponent_readback_root(root: &Element, now: &Element) -> R<()> {
    if now.path == root.path && now.name == root.name {
        Ok(())
    } else {
        Err(unavailable(
            "opponent report changed while its tab was binding",
        ))
    }
}

fn goal_body(root: &Element) -> R<Option<Element>> {
    let bodies: Vec<_> = named(root, &[GOAL_BODY])?
        .into_iter()
        .filter(inside_report_body)
        .collect();
    if bodies.is_empty() {
        return Ok(None);
    }
    unique(bodies, "visible Goal Analysis content").map(Some)
}

fn goal_body_texts(body: &Element) -> R<Vec<Element>> {
    Ok(texts(body)?
        .into_iter()
        .filter(|n| body.contains(n) && inside_report_body(n))
        .collect())
}

/// A manually selected Goal Analysis tab cannot borrow stale canonical fields
/// from the rest of the report. C21's own Assist. layouts are handled first.
fn read_already_selected_goal(
    ids: &[&str],
    root: &Element,
    tab: &team_analysis::ActiveTab,
) -> ToolResult {
    let no_sections = || {
        unavailable(
            "Goal Analysis is selected but no supported report sections are bound; tab left unchanged",
        )
    };
    let body = goal_body(root)?.ok_or_else(no_sections)?;
    let visible = goal_body_texts(&body)?;
    let rows = row_nodes(&body, &visible)?;
    let now = panel(ids)?;
    verify_opponent_readback_root(root, &now)?;
    if checked_goal_tab(&now)?.as_ref() != Some(tab)
        || !goal_body(&now)?.is_some_and(|owner| owner.path == body.path)
    {
        return Err(unavailable(
            "Goal Analysis selection changed or its content moved while reading; tab left unchanged",
        ));
    }
    // Preserve only previously supported, explicitly named section owners. The
    // unlabelled timing, position or finishing charts do not prove direction.
    report_for(&visible, &rows, |field| {
        matches!(
            field,
            "goals_for" | "goals_against" | "assists_for" | "assists_against"
        )
    })
    .ok_or_else(no_sections)
}

fn goal_readback_owner(
    root: &Element,
    target: &Element,
    composition: Option<&str>,
) -> R<Option<(team_analysis::ActiveTab, Element)>> {
    let Some(active) = team_analysis::active_tab(root, GOAL)? else {
        return Ok(None);
    };
    if !active.selects(target) {
        return Err(unavailable("a different Goal Analysis tab became selected"));
    }
    let Some(body) = goal_body(root)? else {
        return Ok(None);
    };
    if let Some(comp) = composition {
        let owners: Vec<_> = named(root, &[comp])?
            .into_iter()
            .filter(|n| n.under("TabsContent") && inside_report_body(n))
            .collect();
        if owners.is_empty() {
            return Ok(None);
        }
        let owner = unique(owners, "Goal Analysis composition")?;
        if !owner.contains(&body) {
            return Err(unavailable(
                "Goal Analysis content does not belong to the selected tab",
            ));
        }
    }
    Ok(Some((active, body)))
}

fn read_goal_after_press(
    ids: &[&str],
    root: &Element,
    target: &Element,
    composition: Option<&str>,
) -> R<Option<Value>> {
    // Binding may get ahead of selection. Poll the same report until both
    // are proved; never press the tab again to try and settle it.
    let Some((selected, body)) = goal_readback_owner(root, target, composition)? else {
        return Ok(None);
    };
    let visible = goal_body_texts(&body)?;
    let rows = row_nodes(&body, &visible)?;
    let now = panel(ids)?;
    verify_opponent_readback_root(root, &now)?;
    if !goal_readback_owner(&now, target, composition)?
        .is_some_and(|(active, pane)| active == selected && pane.path == body.path)
    {
        return Err(unavailable(
            "Goal Analysis selection or content changed after the tab press",
        ));
    }
    if let Some(mut out) = report(&visible, &rows) {
        out["analysis_tab"] = json!(selected.title);
        return Ok(Some(out));
    }
    // Preserve the existing literal-text fallback only with a proved
    // composition. Visible text is not a canonical goal or assist section.
    Ok(composition.and_then(|_| {
        let observed: Vec<_> = visible.iter().filter_map(content).collect();
        (!observed.is_empty()).then(|| {
            json!({
                "sections":{},
                "not_rendered":SECTIONS.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
                "analysis_tab":selected.title,
                "analysis_texts":observed,
                "scope":"visible_analysis_tab"
            })
        })
    }))
}

fn require_no_outgoing_goal_data(root: &Element) -> R<()> {
    if team_analysis::active_tab(root, GOAL)?.is_some() || visible_goal_evidence(root)? {
        return Err(unavailable(
            "Goal Analysis is visible while another report tab is binding",
        ));
    }
    Ok(())
}

pub(crate) fn opponent(_: &Value) -> ToolResult {
    let ids = &["TeamReportSite", "OpponentReportCard"];
    let root = panel(ids)?;
    if let Some(positions) = position_analysis::read_if_active(&root, ids)? {
        return Ok(positions);
    }
    if let Some(radars) = team_analysis::read_if_active(&root, ids)? {
        return Ok(radars);
    }
    if let Some(tables) = formation_analysis::read_if_active(&root, ids)? {
        return Ok(tables);
    }
    if let Some(set_pieces) = set_piece_analysis::read_if_active(&root, ids)? {
        return Ok(set_pieces);
    }
    if let Some(goal_tab) = checked_goal_tab(&root)? {
        if let Some(timing) = goal_timing::read_if_active(&root, ids, &goal_tab)? {
            return Ok(timing);
        }
        if let Some(assists) = assist_analysis::read_if_active(&root, ids, Some(&goal_tab))? {
            return Ok(assists);
        }
        return read_already_selected_goal(ids, &root, &goal_tab);
    }
    if let Some(overview) = overview::read_if_active(&root, ids)? {
        return Ok(overview);
    }
    let ns = texts(&root)?;
    let rows = row_nodes(&root, &ns)?;
    if checked_goal_tab(&root)?.is_some() {
        return Err(unavailable(
            "Goal Analysis is selected but its selection changed while reading; tab left unchanged",
        ));
    }
    if let Some(v) = report(&ns, &rows) {
        return Ok(v);
    }
    let sections_missing = || SECTIONS.iter().map(|(key, _)| *key).collect::<Vec<_>>();
    // Known default TeamReportSite layout. Its manager/next match and notable players
    // are not a predicted XI, goal analysis or an expected formation.
    let clean: Vec<_> = ns
        .iter()
        .filter(|n| content(n).is_some())
        .cloned()
        .collect();
    let overview = super::opposition::parse_overview(&clean);
    let overview_reply = || {
        (overview["next_match"]["opponent"].is_string() || overview["notable_players"].as_array().is_some_and(|v|!v.is_empty())).then(|| json!({"sections":{},"overview":overview,"not_rendered":sections_missing(),"scope":"visible_opponent_overview"}))
    };
    // These are analysis *tabs* in the existing opposition report, not a new
    // search for some other club. Prefer formation if both tabs exist.
    for (goal, labels) in [
        (false, &["Análise da Formação", "Formation Analysis"][..]),
        (
            true,
            &["Análise dos Golos", "Goal Analysis", "Goals Analysis"][..],
        ),
        (
            false,
            &["Análise das Bolas Paradas", "Set Piece Analysis"][..],
        ),
    ] {
        let Some(tab) = read_tab_target(&root, labels)? else {
            continue;
        };
        let composition = tab
            .ancestors
            .iter()
            .take_while(|a| a.as_str() != "TabButtons")
            .find(|a| a.ends_with("GridCompositionSet"));
        let read_other = |r: &Element, ns: &[Element]| {
            let Some(comp) = composition else {
                // Older reports have no identifiable content owner for this tab.
                // Any newly visible structure is still a valid report snapshot,
                // but cannot be attributed to the selected analysis tab.
                return Ok(report(ns, &row_nodes(r, ns)?));
            };
            let panes: Vec<_> = named(r, &[comp.as_str()])?
                .into_iter()
                .filter(|n| n.under("TabsContent"))
                .collect();
            if panes.is_empty() {
                return Ok(None);
            }
            let pane = unique(panes, "active analysis content")?;
            let visible: Vec<_> = ns.iter().filter(|n| pane.contains(n)).cloned().collect();
            // The outgoing pane can still supply canonical fields while the destination
            // binds. Do not attribute those fields to the tab we just selected.
            if let Some(mut out) = report(&visible, &row_nodes(&pane, &visible)?) {
                out["analysis_tab"] = json!(ui::plain(&tab));
                return Ok(Some(out));
            }
            // Generic analysis text may be useful without inferring which statistic it is.
            let observed: Vec<_> = visible.iter().filter_map(content).collect();
            Ok((!observed.is_empty()).then(|| json!({"sections":{},"not_rendered":sections_missing(),
                "analysis_tab":ui::plain(&tab),"analysis_texts":observed,"scope":"visible_analysis_tab"})))
        };
        let outcome = open_read_tab(ids, &root, &tab, check_opponent_fallback, |r| {
            verify_opponent_readback_root(&root, r)?;
            if goal {
                return read_goal_after_press(ids, r, &tab, composition.map(String::as_str));
            }
            require_no_outgoing_goal_data(r)?;
            let result = read_other(r, &texts(r)?)?;
            let now = panel(ids)?;
            verify_opponent_readback_root(&root, &now)?;
            require_no_outgoing_goal_data(&now)?;
            Ok(result)
        })?;
        return outcome
            .or_else(|| {
                overview_reply().map(|mut v| {
                    v["scope"] = json!("overview_before_tab_selection");
                    v["analysis_status"] = json!("tab_content_not_confirmed");
                    v
                })
            })
            .ok_or_else(|| {
                unavailable("analysis tab selected; no verifiable report data has bound")
            });
    }
    overview_reply().ok_or_else(|| unavailable("no bound opponent analysis sections, supported analysis tab or identifiable report overview"))
}
const FORECAST: &[&str] = &[
    "FinanceProjectionsData",
    "FiveYearProjection",
    "FinanceProjectionsTable",
    "ClubFinanceProjections",
];
fn one(ns: &[Element], ids: &[&str]) -> R<Option<String>> {
    let vs: Vec<_> = ns
        .iter()
        .filter(|n| anchored(n, ids))
        .filter_map(content)
        .collect();
    if vs.len() > 1 {
        return Err(unavailable(format!("ambiguous displayed field {}", ids[0])));
    }
    Ok(vs.into_iter().next())
}
fn start_year(s: &str) -> Option<u16> {
    // A season label, not a four-digit substring of a date, amount or annotation.
    // These are displayed data, not locators. Preserve the original value in the reply.
    let text = super::labels::norm(s);
    let label = ["season ", "época ", "temporada "]
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
        .unwrap_or(&text)
        .trim();
    let (year, end) = label
        .split_once(['/', '-', '–'])
        .map_or((label, None), |(y, e)| (y.trim(), Some(e.trim())));
    if year.len() != 4 || !year.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let y = year.parse::<u16>().ok().filter(|y| *y >= 1900)?;
    if let Some(end) = end {
        let expected = match end.len() {
            2 => (y + 1) % 100,
            4 => y + 1,
            _ => return None,
        };
        if !end.bytes().all(|b| b.is_ascii_digit()) || end.parse::<u16>().ok()? != expected {
            return None;
        }
    }
    Some(y)
}

// Match a displayed amount, not a balance heading, a quarter or a calendar
// date. Never interpret separators numerically or change the currency.
fn looks_like_amount(s: &str) -> bool {
    let digit = |c: char| c.is_ascii_digit();
    let (Some(first), Some(last)) = (s.find(digit), s.rfind(digit)) else {
        return false;
    };
    let affix = |part: &str, suffix: bool| {
        let plain: String = part
            .chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '+' | '-' | '−' | '(' | ')'))
            .collect();
        let currency = |x: &str| {
            [
                "", "£", "€", "$", "¥", "₹", "₩", "kr", "R$", "US$", "A$", "C$", "NZ$", "EUR",
                "GBP", "USD", "CHF", "JPY", "CAD", "AUD", "NZD", "BRL", "CNY", "INR", "KRW", "NOK",
                "SEK", "DKK",
            ]
            .contains(&x)
        };
        currency(&plain)
            || (suffix
                && plain
                    .strip_prefix(['M', 'm', 'k', 'K', 'B', 'b'])
                    .is_some_and(currency))
    };
    if !affix(&s[..first], false) || !affix(&s[last + 1..], true) {
        return false;
    }
    let body = s[first..=last].replace(char::is_whitespace, " ");
    let whole = match body.rfind(['.', ',']) {
        Some(i) if body[i + 1..].len() <= 2 => {
            if body[..i].contains(body.as_bytes()[i] as char) || !body[i + 1..].chars().all(digit) {
                return false;
            }
            &body[..i]
        }
        _ => body.as_str(),
    };
    let Some(sep) = whole.chars().find(|c| !digit(*c)) else {
        return true;
    };
    if !matches!(sep, '.' | ',' | ' ' | '\'') {
        return false;
    }
    let mut groups = whole.split(sep);
    groups.next().is_some_and(|g| (1..=3).contains(&g.len()))
        && groups.all(|g| g.len() == 3 && g.chars().all(digit))
}
fn amount(ns: &[Element], ids: &[&str]) -> R<Option<String>> {
    // Debt headings, dashes and "not available" are not amounts. A real zero is.
    let candidates: Vec<_> = ns
        .iter()
        .filter(|n| anchored(n, ids))
        .filter_map(content)
        .filter(|v| looks_like_amount(v))
        .collect();
    if candidates.len() > 1 {
        return Err(unavailable(format!(
            "ambiguous displayed amount {}",
            ids[0]
        )));
    }
    Ok(candidates.into_iter().next())
}
fn projection(ns: &[Element], rows: &[Element]) -> R<Option<Value>> {
    let mut by_row: BTreeMap<String, Vec<Element>> = BTreeMap::new();
    for n in ns
        .iter()
        .filter(|n| anchored(n, FORECAST) && content(n).is_some())
    {
        if let Some(path) = owner(n, rows) {
            by_row.entry(path.to_owned()).or_default().push(n.clone());
        }
    }
    let mut years = Vec::new();
    let mut unique_years = std::collections::BTreeSet::new();
    for row in by_row.values() {
        let Some(year) = one(row, &["Year", "Season", "ProjectionYear", "YearLabel"])? else {
            continue;
        };
        let Some(start) = start_year(&year) else {
            continue;
        };
        let balance = amount(row, &["ProjectedBalance", "Balance", "ProjectionsValue"])?;
        let income = amount(row, &["ProjectedIncome", "Income"])?;
        let expenditure = amount(row, &["ProjectedExpenditure", "Expenditure"])?;
        if balance.is_none() && income.is_none() && expenditure.is_none() {
            continue;
        }
        if !unique_years.insert(start) {
            return Err(unavailable(
                "duplicate projection year; inspect finance panel",
            ));
        }
        years
            .push(json!({"year":year,"balance":balance,"income":income,"expenditure":expenditure}));
    }
    if years.len() > 5 {
        return Err(unavailable(
            "ambiguous forecast horizon: more than five annual rows",
        ));
    }
    let net = amount(ns, &["NetDebtValue", "NetDebt"])?;
    let transfers = amount(ns, &["TransferDebtValue", "TransferDebt"])?;
    if years.is_empty() && net.is_none() && transfers.is_none() {
        return Ok(None);
    }
    years.sort_by_key(|row| row["year"].as_str().and_then(start_year));
    let full = unique_years.len() == 5
        && unique_years
            .last()
            .zip(unique_years.first())
            .is_some_and(|(hi, lo)| hi - lo == 4);
    Ok(Some(
        json!({"annual":years,"complete_five_years":full,"net_debt":net,"transfer_debt":transfers,"scope":"visible_finance_panel"}),
    ))
}
// #297: game_finances_read identifies the overview by OveralValue (FM spelling)
// or IncomeValue and reads ProjectionsValue by name. Some layouts do not include
// "Projection" among the bridge's limited named ancestors. Do not adopt a value
// from a forecast row, a subcard or a tab heading as the season's projection.
fn season_projection(root: &Element, ns: &[Element]) -> R<Option<String>> {
    if root.name.as_deref() != Some("ClubFinancesCard") {
        return Ok(None);
    }
    let overview = ns.iter().any(|n| {
        root.contains(n)
            && matches!(n.name.as_deref(), Some("OveralValue" | "IncomeValue"))
            && content(n).is_some()
    });
    let summary: Vec<_> = ns
        .iter()
        .filter(|n| {
            root.contains(n)
                && n.name.as_deref() == Some("ProjectionsValue")
                && (n.under("Projection") || overview)
                && !n.under("FinanceProjectionsCard")
                && !anchored(n, FORECAST)
                && !n
                    .ancestors
                    .iter()
                    .any(|id| id.ends_with("Row") || matches!(id.as_str(), "row" | "table-row"))
        })
        .cloned()
        .collect();
    amount(&summary, &["ProjectionsValue"])
}

fn overview_reply(season: &str) -> Value {
    json!({"annual":[],"complete_five_years":false,
       "net_debt":null,"transfer_debt":null,"season_projection":season,"scope":"visible_finance_overview"})
}

fn projection_path(metric: &str, season: &str, field: &str) -> String {
    format!("{metric}.ProjectionEndOfSeason{season}.{field}")
}

fn native_projection_properties() -> Vec<String> {
    let mut props = vec!["NetDebt".to_string(), "TransferDebt".to_string()];
    for metric in [
        "ProjectionBalance",
        "ProjectionTurnover",
        "ProjectionExpenditure",
        "ProjectionTotalWageCosts",
        "ProjectionTransferBudget",
    ] {
        for season in ["One", "Two", "Three"] {
            props.push(projection_path(metric, season, "PropertyValue"));
        }
    }
    for season in ["One", "Two", "Three"] {
        props.push(projection_path("ProjectionBalance", season, "ThisSeason"));
    }
    props
}

fn native_projection_values() -> Option<BTreeMap<String, String>> {
    let props = native_projection_properties();
    let mut values = BTreeMap::new();
    for chunk in props.chunks(8) {
        let batch: Vec<String> = chunk.to_vec();
        let reply = super::bridge::club_values(&batch).ok()?;
        for row in reply["values"].as_array()? {
            let name = row["name"].as_str()?;
            if let Some(value) = row["value"].as_str() {
                values.insert(name.to_string(), value.to_string());
            }
        }
    }
    Some(values)
}

fn native_finance_projections(season: Option<&str>) -> Option<Value> {
    let values = native_projection_values()?;
    let get = |path: String| values.get(&path).map(String::as_str);
    let mut annual = Vec::new();
    for word in ["One", "Two", "Three"] {
        let Some(year) = get(projection_path("ProjectionBalance", word, "ThisSeason")) else {
            continue;
        };
        let balance = get(projection_path("ProjectionBalance", word, "PropertyValue"));
        let income = get(projection_path("ProjectionTurnover", word, "PropertyValue"));
        let expenditure = get(projection_path(
            "ProjectionExpenditure",
            word,
            "PropertyValue",
        ));
        if balance.is_none() && income.is_none() && expenditure.is_none() {
            continue;
        }
        annual.push(json!({
            "year": year,
            "balance": balance,
            "income": income,
            "expenditure": expenditure,
            "wage_costs": get(projection_path("ProjectionTotalWageCosts", word, "PropertyValue")),
            "transfer_budget": get(projection_path("ProjectionTransferBudget", word, "PropertyValue")),
        }));
    }
    let net_debt = get("NetDebt".to_string());
    let transfer_debt = get("TransferDebt".to_string());
    if annual.is_empty() && net_debt.is_none() && transfer_debt.is_none() {
        return None;
    }
    let scope = if annual.is_empty() {
        "native_club_reference_debt"
    } else {
        "native_club_reference_projection"
    };
    Some(json!({
        "annual": annual,
        "complete_five_years": false,
        "net_debt": net_debt,
        "transfer_debt": transfer_debt,
        "season_projection": season,
        "projection_status": if scope == "native_club_reference_projection" {
            "native_three_season_projection"
        } else {
            "native_debt_only"
        },
        "scope": scope,
        "amount_format": "game_raw",
    }))
}

pub(crate) fn finances(arguments: &Value) -> ToolResult {
    let mut value = finances_ui(arguments)?;
    let annual_empty = value["annual"]
        .as_array()
        .is_none_or(|rows| rows.is_empty());
    if (annual_empty || value["net_debt"].is_null() || value["transfer_debt"].is_null())
        && let Some(native) = native_finance_projections(value["season_projection"].as_str())
    {
        if annual_empty {
            if native["annual"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty())
            {
                let mut merged = native;
                if merged["season_projection"].is_null() {
                    merged["season_projection"] = value["season_projection"].clone();
                }
                value = merged;
            } else {
                if value["net_debt"].is_null() {
                    value["net_debt"] = native["net_debt"].clone();
                }
                if value["transfer_debt"].is_null() {
                    value["transfer_debt"] = native["transfer_debt"].clone();
                }
            }
        } else {
            if value["net_debt"].is_null() {
                value["net_debt"] = native["net_debt"].clone();
            }
            if value["transfer_debt"].is_null() {
                value["transfer_debt"] = native["transfer_debt"].clone();
            }
        }
    }
    Ok(value)
}

fn finances_ui(_: &Value) -> ToolResult {
    let ids = &["ClubFinancesCard", "FinanceProjectionsCard"];
    let root = panel(ids)?;
    let ns = texts(&root)?;
    let read = |r: &Element, ns: &[Element]| projection(ns, &row_nodes(r, ns)?);
    if let Some(v) = read(&root, &ns)? {
        return Ok(v);
    }
    // The verified Finances overview exposes the current season's projection
    // without an annual date. Never fabricate five years, a season or zero debt.
    let season = season_projection(&root, &ns)?;
    let partial = || season.as_deref().map(overview_reply);
    if let Some(tab) = read_tab_target(&root, &["Projeções", "Projecções", "Projections"])? {
        return open_read_tab(ids, &root, &tab, |_| Ok(()), |r| read(r, &texts(r)?))?
            .or_else(|| {
                partial().map(|mut v| {
                    v["scope"] = json!("overview_before_tab_selection");
                    v["projection_status"] = json!("tab_content_not_confirmed");
                    v
                })
            })
            .ok_or_else(|| {
                unavailable("projections tab selected; annual rows and debt amounts have not bound")
            });
    }
    if let Some(v) = partial() {
        return Ok(v);
    }
    // The parent read can return when the balance has bound, before the
    // projection tile itself. Retry only on the same panel and without presses.
    ui::poll_for(ui::READ_BACK_TRIES, || {
        let now = panel(ids)?;
        if now.path != root.path || now.name != root.name {
            return Err(unavailable("finance card changed before projection values bound"));
        }
        let fresh = texts(&now)?;
        if let Some(v) = read(&now, &fresh)? {
            return Ok(Some(v));
        }
        Ok(season_projection(&now, &fresh)?.as_deref().map(overview_reply))
    })?
    .ok_or_else(|| unavailable(
        "no projection/debt data or uniquely identifiable projections tab in the visible finances card",
    ).next("Capture visible ProjectionsValue, OveralValue, IncomeValue and TabButtons under the current ClubFinancesCard with game_ui_find. No debt or annual projection was inferred."))
}

#[cfg(test)]
mod navigation_tests;
