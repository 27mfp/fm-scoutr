//! Read the captured formation-usage tables on an already-selected analysis tab.
use super::{
    Element, R, SECTIONS, Value, json, named, panel, team_analysis, texts, ui, unavailable, unique,
    visible,
};
use crate::game::labels;
use std::collections::{BTreeMap, BTreeSet};

const TAB: &str = "FormationAnalysis";
const POSITIVE: &str = "tifo-text-communication-feedback-positive";
const NEGATIVE: &str = "tifo-text-communication-feedback-negative";

fn has(el: &Element, class: &str) -> bool {
    el.classes.iter().any(|c| c == class)
}

fn body(el: &Element) -> bool {
    ![
        "FloatingElement",
        "GenericModalDialog",
        "TabButtons",
        "ReportHeader",
    ]
    .iter()
    .any(|id| el.under(id))
}

fn typed(root: &Element, kind: &str) -> R<Vec<Element>> {
    Ok(visible(json!({"under":root.path,"type":kind}))?
        .into_iter()
        .filter(|el| root.contains(el) && body(el))
        .collect())
}

fn direct_slot(parent: &Element, child: &Element) -> Option<usize> {
    child
        .path
        .strip_prefix(&format!("{}/", parent.path))?
        .parse()
        .ok()
}

fn direct_slots<'a>(
    parent: &Element,
    children: &'a [Element],
    start: usize,
) -> R<Vec<&'a Element>> {
    let mut slots = BTreeMap::new();
    for child in children {
        if let Some(slot) = direct_slot(parent, child)
            && (!(start..start + 4).contains(&slot) || slots.insert(slot, child).is_some())
        {
            return Err(unavailable(
                "formation table has unexpected or duplicate column slots",
            ));
        }
    }
    if slots.len() != 4 {
        return Err(unavailable(
            "formation table is missing a confirmed column slot",
        ));
    }
    Ok(slots.into_values().collect())
}

fn is_header_template(pane: &Element, n: &Element) -> bool {
    direct_slot(pane, n) == Some(0)
        && has(n, "streamed-table__header")
        && has(n, "streamed-table__column")
}

fn trailing_header_receipt(
    h: &Element,
    panes: &[Element],
    templates: &[Element],
    texts: &[Element],
) -> R<Vec<String>> {
    let prefix = format!("{}/", h.path);
    if panes.iter().any(|pane| {
        pane.path
            .strip_prefix(&prefix)
            .is_some_and(|rest| !rest.contains('/') && direct_slot(h, pane).is_none())
    }) {
        return Err(unavailable(
            "formation table header Pane owner is not a numeric slot",
        ));
    }
    let mut trailing = panes.iter().filter(|p| direct_slot(h, p) == Some(4));
    let Some(pane) = trailing.next() else {
        return Ok(Vec::new());
    };
    if trailing.next().is_some() || pane.path != format!("{prefix}4") {
        return Err(unavailable(
            "formation table trailing header Pane is ambiguous",
        ));
    }

    // Both live tables include exactly one trailing Pane with the normal header
    // template but no rendered label. It is not a fifth data column. Never
    // ignore a text-bearing Pane, a different template or any other slot.
    let template = unique(
        templates
            .iter()
            .filter(|n| {
                pane.contains(n)
                    && (has(n, "streamed-table__header") || has(n, "streamed-table__column"))
            })
            .collect(),
        "trailing formation table header template",
    )?;
    if !is_header_template(pane, template)
        || texts
            .iter()
            .any(|n| pane.contains(n) && ui::plain(n).is_some())
    {
        return Err(unavailable(
            "formation table trailing header Pane is not the observed empty template",
        ));
    }
    Ok(vec![pane.path.clone(), template.path.clone()])
}

fn own_text<'a>(owner: &Element, nodes: &'a [Element]) -> R<(&'a Element, String)> {
    unique(
        nodes
            .iter()
            .filter(|n| owner.contains(n) && body(n))
            .filter_map(|n| ui::plain(n).map(|s| (n, s)))
            .collect(),
        "text within a formation-table column",
    )
}

fn formation(s: &str) -> bool {
    let Some(token) = s.split_whitespace().next() else {
        return false;
    };
    let Some(parts) = token
        .split(['-', '–', '‑'])
        .map(|w| w.parse::<u8>().ok().filter(|v| (1..=9).contains(v)))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    (3..=5).contains(&parts.len()) && parts.iter().map(|&v| u16::from(v)).sum::<u16>() == 10
}

fn percentage(s: &str) -> bool {
    let Some(p) = s.strip_suffix('%').map(str::trim) else {
        return false;
    };
    !p.is_empty()
        && p.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b','))
        && p.replace(',', ".")
            .parse::<f64>()
            .is_ok_and(|v| (0.0..=100.0).contains(&v))
}

fn whole(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

#[derive(PartialEq, Eq)]
struct ReportTable {
    path: String,
    phase_oop: bool,
    receipt_paths: Vec<String>,
    headers: Vec<String>,
    rows: Vec<[String; 4]>,
}

fn read_table(table: &Element, oop: bool) -> R<ReportTable> {
    if oop != table.under("OOP-BindingRemapper") || oop != table.under("LocalFormationChosen") {
        return Err(unavailable("formation table phase owner is ambiguous"));
    }
    let h = unique(
        typed(table, "ResizablePanes")?
            .into_iter()
            .filter(|n| {
                n.name.as_deref() == Some("column-headers") && n.under("ScrollView_Headers")
            })
            .collect(),
        "formation table header",
    )?;
    if !has(&h, "row-direction-inverted") || has(&h, "row-direction-normal") {
        return Err(unavailable(
            "formation table header direction is not the observed layout",
        ));
    }

    let mut panes = typed(&h, "Pane")?;
    let templates = typed(&h, "TemplateContainer")?;
    let ns = texts(table)?;
    let mut receipt_paths = vec![h.path.clone()];
    receipt_paths.extend(trailing_header_receipt(&h, &panes, &templates, &ns)?);
    panes.retain(|pane| direct_slot(&h, pane) != Some(4));
    let mut headers = Vec::new();
    for pane in direct_slots(&h, &panes, 0)? {
        let template = unique(
            templates
                .iter()
                .filter(|n| is_header_template(pane, n))
                .collect(),
            "formation table column header template",
        )?;
        let (el, label) = own_text(template, &ns)?;
        if !el.under("TIFO-TableHeaderTemplate") {
            return Err(unavailable(
                "formation column has no verified header template",
            ));
        }
        receipt_paths.extend([pane.path.clone(), template.path.clone(), el.path.clone()]);
        headers.push(label);
    }
    headers.reverse();

    let mut rows: Vec<_> = typed(table, "BindingRoot")?
        .into_iter()
        .filter(|n| has(n, "streamed-table__row") && !n.under("column-headers"))
        .collect();
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    if rows.is_empty() || rows.len() > 16 {
        return Err(unavailable("no bounded formation table rows are visible"));
    }
    let unique_rows: BTreeSet<_> = rows.iter().map(|n| &n.path).collect();
    if unique_rows.len() != rows.len()
        || rows.iter().enumerate().any(|(i, row)| {
            rows[i + 1..]
                .iter()
                .any(|r| row.contains(r) || r.contains(row))
        })
    {
        return Err(unavailable("formation table row owners overlap"));
    }
    // The disabled controller spacer is not a data cell. If an actual visible
    // text cell lacks a verified row owner, don't quietly omit it.
    let cells: Vec<_> = typed(table, "Cell")?
        .into_iter()
        .filter(|cell| {
            ns.iter()
                .any(|n| cell.contains(n) && body(n) && ui::plain(n).is_some())
        })
        .collect();
    if cells
        .iter()
        .any(|cell| !rows.iter().any(|row| direct_slot(row, cell).is_some()))
    {
        return Err(unavailable(
            "visible formation table cell has no direct row owner",
        ));
    }
    let mut records = Vec::new();
    let mut opportunity_witness = false;
    for row in rows {
        if !has(&row, "row-direction-normal")
            || has(&row, "row-direction-inverted")
            || !has(&row, "streamed-list-view__disable-controller-cell")
        {
            return Err(unavailable(
                "formation table row direction or structure changed",
            ));
        }
        receipt_paths.push(row.path.clone());
        let mut texts = Vec::new();
        // Header Pane slots 0..3 are inverted; data Cell slots 1..4 are normal.
        // Match physical owners, not the bridge visitation order. Formation and
        // percentage independently anchor the offset and direction (as with
        // Team/Pos in standings); the last integer has an observed phase style.
        for (index, cell) in direct_slots(&row, &cells, 1)?.into_iter().enumerate() {
            if !has(cell, "streamed-table__cell") {
                return Err(unavailable("formation table cell template changed"));
            }
            let (el, raw) = own_text(cell, &ns)?;
            let pos = has(el, POSITIVE);
            let neg = has(el, NEGATIVE);
            if (index != 3 && (pos || neg)) || (index == 3 && (if oop { pos } else { neg })) {
                return Err(unavailable(
                    "formation opportunity style disagrees with the physical column",
                ));
            }
            opportunity_witness |= index == 3
                && raw.bytes().any(|b| matches!(b, b'1'..=b'9'))
                && if oop { neg } else { pos };
            receipt_paths.extend([cell.path.clone(), el.path.clone()]);
            texts.push(raw);
        }
        let [name, freq, starts, chances]: [String; 4] = texts
            .try_into()
            .map_err(|_| unavailable("formation table row is incomplete"))?;
        if !formation(&name) || !percentage(&freq) || !whole(&starts) || !whole(&chances) {
            return Err(unavailable(
                "formation table cells do not confirm the observed column alignment",
            ));
        }
        records.push([name, freq, starts, chances]);
    }
    if !opportunity_witness {
        return Err(unavailable(
            "formation table has no independently styled opportunity cell",
        ));
    }
    Ok(ReportTable {
        path: table.path.clone(),
        phase_oop: oop,
        receipt_paths,
        headers,
        rows: records,
    })
}

// Compare complete header sets in display order, never individual translated
// alternatives. The English OOP column is abbreviated in the captured report.
// These are displayed data, not locators; the physical phase owners, inverted
// header slots, normal cell slots and independent colour witness still apply.
fn validate_headers(ip: &[String], oop: &[String]) -> R<()> {
    let matches = |headers: &[String], expected: [&str; 4]| {
        headers.len() == expected.len()
            && headers
                .iter()
                .zip(expected)
                .all(|(label, name)| labels::norm(label) == name)
    };
    let pt = matches(
        ip,
        ["formação", "frequência", "início", "oportunidades para"],
    ) && matches(
        oop,
        ["formação", "frequência", "início", "oportunidades contra"],
    );
    let en = matches(ip, ["formation", "frequency", "started", "chances for"])
        && matches(oop, ["formation", "frequency", "started", "chances ag"]);
    if !pt && !en {
        return Err(unavailable(
            "formation table header labels or order do not match one observed PT or EN layout",
        ));
    }
    Ok(())
}

fn read(root: &Element) -> R<(Vec<String>, Vec<ReportTable>)> {
    let owner = unique(
        named(root, &["TeamReportExpectedFormation"])?
            .into_iter()
            .filter(|n| {
                body(n)
                    && n.under("ExpectedFormation")
                    && n.under("TabsContent")
                    && n.under("TeamReportFormationAnalysis")
            })
            .collect(),
        "visible ExpectedFormation analysis body",
    )?;
    let tables: Vec<_> = typed(&owner, "StreamedTable")?
        .into_iter()
        .filter(|n| {
            n.under("isformationsused")
                && has(n, "streamed-table")
                && has(n, "navigatable-no-cursor")
        })
        .collect();
    let [a, b]: [Element; 2] = tables
        .try_into()
        .map_err(|_| unavailable("expected the two observed formation-usage tables"))?;
    if a.path == b.path || a.contains(&b) || b.contains(&a) {
        return Err(unavailable("formation-usage table owners overlap"));
    }
    // A name in a capped ancestor list is not enough on its own. Establish
    // the actual remapper and local-formation owner by their fresh paths.
    let remapper = unique(
        named(&owner, &["OOP-BindingRemapper"])?
            .into_iter()
            .filter(|r| body(r) && (r.contains(&a) || r.contains(&b)))
            .collect(),
        "out-of-possession formation remapper",
    )?;
    let local = unique(
        named(&remapper, &["LocalFormationChosen"])?
            .into_iter()
            .filter(|n| body(n) && (n.contains(&a) || n.contains(&b)))
            .collect(),
        "out-of-possession local-formation owner",
    )?;
    let mut reports = Vec::new();
    for t in [a, b] {
        let oop = local.contains(&t);
        if remapper.contains(&t) != oop {
            return Err(unavailable(
                "formation table phase path does not match the remapper owner",
            ));
        }
        reports.push(read_table(&t, oop)?);
    }
    reports.sort_by_key(|r| r.phase_oop);
    if reports[0].phase_oop || !reports[1].phase_oop {
        return Err(unavailable(
            "could not distinguish possession and out-of-possession tables",
        ));
    }
    validate_headers(&reports[0].headers, &reports[1].headers)?;
    Ok((vec![owner.path, remapper.path, local.path], reports))
}

pub(super) fn read_if_active(root: &Element, report_ids: &[&str]) -> R<Option<Value>> {
    let Some(tab) = team_analysis::active_tab(root, TAB)? else {
        // A visible expected pane can outlast the outer tab's active marker.
        // Never let that ambiguous state fall through to automatic navigation.
        if root.name.as_deref() == Some("TeamReportSite") {
            super::expected_tactics::require_no_expected_view(root)?;
        }
        return Ok(None);
    };
    if let Some(expected) = super::expected_tactics::read_if_active(root, report_ids, &tab)? {
        return Ok(Some(expected));
    }
    if let Some(style) = super::expected_tactical_style::read_if_active(root, report_ids, &tab)? {
        return Ok(Some(style));
    }
    let confirm = || {
        let now = panel(report_ids)?;
        if now.path == root.path
            && now.name == root.name
            && team_analysis::active_tab(&now, TAB)?.as_ref() == Some(&tab)
        {
            super::expected_tactics::require_no_expected_view(&now)
        } else {
            Err(unavailable(
                "formation analysis report or selected tab changed while reading",
            ))
        }
    };
    let first = read(root)?;
    confirm()?;
    ui::pause();
    confirm()?;
    let second = read(root)?;
    confirm()?;
    if first != second {
        return Err(unavailable(
            "formation table owner or content changed while reading",
        ));
    }
    let tables: Vec<_> = second.1.into_iter().map(|t| {
        let rows: Vec<_> = t.rows.into_iter().map(|[formation, frequency, starts, opportunities]|
            json!({"formation":formation,"frequency":frequency,"starts":starts,"opportunities":opportunities})
        ).collect();
        json!({"phase":if t.phase_oop {"out_of_possession"} else {"in_possession"},"headers":t.headers,"rows":rows})
    }).collect();
    Ok(Some(json!({
        "analysis_tab":tab.title,
        "analysis_formation_tables":tables,
        "sections":{},
        "not_rendered":SECTIONS.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        "scope":"visible_formation_usage_tables",
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formation_usage_requires_one_observed_language_and_the_correct_phase() {
        let ip = ["Formation", "Frequency", "Started", "Chances For"].map(String::from);
        let oop = ["Formation", "Frequency", "Started", "Chances Ag"].map(String::from);
        let pt_ip = ["Formação", "Frequência", "Início", "Oportunidades para"].map(String::from);
        let pt_oop = ["Formação", "Frequência", "Início", "Oportunidades contra"].map(String::from);
        assert!(validate_headers(&ip, &oop).is_ok());
        assert!(validate_headers(&pt_ip, &pt_oop).is_ok());
        assert!(validate_headers(&ip, &pt_oop).is_err());
        assert!(validate_headers(&pt_ip, &oop).is_err());
        assert!(validate_headers(&oop, &ip).is_err());
        assert!(validate_headers(&ip, &ip).is_err());
        assert!(validate_headers(&ip, &oop[..3]).is_err());
        for (i, label) in [
            (0, "Formação"),
            (1, "Started"),
            (2, "Starts"),
            (3, "Chances Against"),
        ] {
            let mut changed = oop.clone();
            changed[i] = label.to_owned();
            assert!(validate_headers(&ip, &changed).is_err());
        }
        let mut shifted = ip.clone();
        shifted.swap(1, 2);
        assert!(validate_headers(&shifted, &oop).is_err());
    }
}
