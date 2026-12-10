//! Read the active, visible report; do not open another club, simulate scouting or infer
//! unrendered cells. Keep amounts, seasons and rates exactly as FM displays them.
use super::{
    ui::{self, Element},
    visible_actions::*,
};
use crate::reply::ToolResult;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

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
    (n.shown && !n.under("TabButtons") && !n.under("column-headers"))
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
fn report(ns: &[Element], rows: &[Element]) -> R<Value> {
    let mut out = Map::new();
    let mut missing = Vec::new();
    for (field, ids) in SECTIONS {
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
    if out.is_empty() {
        return Err(unavailable(
            "report present, but none of its expected sections are rendered; select an analysis tab",
        ));
    }
    Ok(json!({"sections":out,"not_rendered":missing,"scope":"visible_report_only"}))
}
pub(crate) fn opponent(_: &Value) -> ToolResult {
    let root = panel(&["TeamReportSite", "OpponentReportCard"])?;
    let ns = texts(&root)?;
    report(&ns, &row_nodes(&root, &ns)?)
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
    // Works for 2027, 2027/28 and season labels in either language. A bare
    // "Year 1", graph axis, currency amount or missing date is not an annual date.
    let y = s
        .split(|c: char| !c.is_ascii_digit())
        .find(|t| t.len() == 4)?
        .parse::<u16>()
        .ok()?;
    (1900..=9999).contains(&y).then_some(y)
}
fn amount(ns: &[Element], ids: &[&str]) -> R<Option<String>> {
    // Debt headings, dashes and "not available" are not amounts. A real zero is.
    let candidates: Vec<_> = ns
        .iter()
        .filter(|n| anchored(n, ids))
        .filter_map(content)
        .filter(|v| v.chars().any(|c| c.is_numeric()))
        .collect();
    if candidates.len() > 1 {
        return Err(unavailable(format!(
            "ambiguous displayed amount {}",
            ids[0]
        )));
    }
    Ok(candidates.into_iter().next())
}
fn projection(ns: &[Element], rows: &[Element]) -> R<Value> {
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
        return Err(unavailable(
            "no annual projections or debt amounts are visible; open the projections/debt view",
        ));
    }
    years.sort_by_key(|row| row["year"].as_str().and_then(start_year));
    let full = unique_years.len() == 5
        && unique_years
            .last()
            .zip(unique_years.first())
            .is_some_and(|(hi, lo)| hi - lo == 4);
    Ok(
        json!({"annual":years,"complete_five_years":full,"net_debt":net,"transfer_debt":transfers,"scope":"visible_finance_panel"}),
    )
}
pub(crate) fn finances(_: &Value) -> ToolResult {
    let root = panel(&["ClubFinancesCard", "FinanceProjectionsCard"])?;
    let ns = texts(&root)?;
    projection(&ns, &row_nodes(&root, &ns)?)
}
