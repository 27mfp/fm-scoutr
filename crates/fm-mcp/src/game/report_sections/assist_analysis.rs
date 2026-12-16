//! Captured PT/EN Assist. and Assists views: visible panel labels, counts and prose only.
use super::{
    Element, R, SECTIONS, Value, content, json, named, panel, team_analysis, texts, ui,
    unavailable, unique,
};
use std::collections::BTreeSet;

const OUTER: &str = "GoalAnalysis";
const OUTER_CONTENT: &str = "GoalAnalysis-Content";
const SECTION: &str = "AssistsSection";
const SIDE: &str = "AssistScoringFrame";
// These are literal observations inside named containers, not button locators.
// Pick one complete vocabulary from the already selected report tab.
struct Locale {
    headings: [&'static str; 2],
    types_title: &'static str,
    labels: [&'static str; 7],
    summary_title: &'static str,
    areas_title: &'static str,
}

const PT: Locale = Locale {
    headings: ["Finalização", "Concedidos"],
    types_title: "Tipos de Assistência",
    labels: [
        "Canto",
        "Livre",
        "Passe Curto",
        "Cruzamento",
        "Lançamento",
        "Passe Longo",
        "Erro do Adversário",
    ],
    summary_title: "Resumo",
    areas_title: "Áreas de Assistências",
};
const EN: Locale = Locale {
    headings: ["Scoring", "Conceding"],
    types_title: "Assist Types",
    labels: [
        "Corner",
        "Free Kick",
        "Short Pass",
        "Cross",
        "Throw-In",
        "Long Ball",
        "Opposition Mistake",
    ],
    summary_title: "Summary",
    areas_title: "Assist Areas",
};

fn in_body(n: &Element) -> bool {
    ![
        "FloatingElement",
        "GenericModalDialog",
        "TabButtons",
        "ReportHeader",
    ]
    .iter()
    .any(|id| n.under(id))
}

fn body_named(root: &Element, ids: &[&str]) -> R<Vec<Element>> {
    Ok(named(root, ids)?.into_iter().filter(in_body).collect())
}

fn active_section(root: &Element) -> R<Option<Element>> {
    let sections = body_named(root, &[SECTION])?;
    if sections.is_empty() {
        return Ok(None);
    }
    let section = unique(sections, "AssistsSection")?;
    let pane = unique(body_named(root, &[OUTER_CONTENT])?, "Goal Analysis content")?;
    if !pane.contains(&section)
        || !section.under(OUTER)
        || !section.under("TabsContent")
        || !body_named(&pane, &["GoalsSection"])?.is_empty()
    {
        return Err(unavailable(
            "Assist. content is not the unique visible Goal Analysis pane",
        ));
    }
    Ok(Some(section))
}

fn visible_owned<'a>(ns: &'a [Element], root: &Element) -> Vec<&'a Element> {
    ns.iter()
        .filter(|n| root.contains(n) && in_body(n))
        .collect()
}

fn label<'a>(ns: &[&'a Element], role: &str, exact: &str) -> R<&'a Element> {
    let n = unique(
        ns.iter()
            .copied()
            .filter(|n| n.name.as_deref() == Some(role))
            .collect(),
        role,
    )?;
    if ui::plain(n).as_deref() != Some(exact) {
        return Err(unavailable(format!(
            "unexpected visible {role} in the Assist. panel"
        )));
    }
    Ok(n)
}

#[derive(Debug, PartialEq, Eq)]
struct Row {
    path: String,
    label: &'static str,
    count: u32,
}

fn type_rows(side: &Element, ns: &[Element], locale: &Locale) -> R<Vec<Row>> {
    let right = unique(body_named(side, &["RightFrame"])?, "Assist. types owner")?;
    let owned = visible_owned(ns, &right);
    let heading = label(&owned, "AssistTypesText", locale.types_title)?;
    // Reject extra or mixed rows instead of picking a matching subset of labels.
    if owned.len() != 1 + 2 * locale.labels.len() || !heading.under("RightFrame") {
        return Err(unavailable("Assist. types do not match one captured list"));
    }
    let header_parent = heading
        .path
        .strip_suffix("/0")
        .ok_or_else(|| unavailable("Assist. types heading is not in its captured slot"))?;
    let list_prefix = format!("{header_parent}/1/");
    let frames = body_named(&right, &["Frame"])?;
    let mut used = BTreeSet::new();
    locale
        .labels
        .into_iter()
        .map(|name| {
            let n = unique(
                owned
                    .iter()
                    .copied()
                    .filter(|n| {
                        n.name.as_deref() == Some("text")
                            && n.under("RightFrame")
                            && ui::plain(n).as_deref() == Some(name)
                    })
                    .collect(),
                "visible Assist. type label",
            )?;
            let row = n
                .path
                .strip_suffix("/0")
                .filter(|p| p.starts_with(&list_prefix))
                .ok_or_else(|| unavailable("Assist. type label has no captured row slot"))?;
            unique(
                frames.iter().filter(|f| f.path == row).collect(),
                "physical Assist. type row Frame",
            )?;
            if !used.insert(row) {
                return Err(unavailable("Assist. types reuse a row"));
            }
            let value_path = format!("{row}/1");
            let value = unique(
                owned
                    .iter()
                    .copied()
                    .filter(|n| {
                        n.path == value_path
                            && n.name.as_deref() == Some("text")
                            && n.under("RightFrame")
                    })
                    .collect(),
                "count in the same Assist. type row",
            )?;
            let count = content(value)
                .and_then(|s| s.parse::<u32>().ok().filter(|n| n.to_string() == s))
                .ok_or_else(|| unavailable("Assist. type count is not a displayed integer"))?;
            Ok(Row {
                path: row.to_owned(),
                label: name,
                count,
            })
        })
        .collect()
}

fn summary(side: &Element, ns: &[Element], locale: &Locale) -> R<Vec<(String, String)>> {
    let side_text = visible_owned(ns, side);
    let title_count = side_text
        .iter()
        .filter(|n| n.name.as_deref() == Some("SummaryText"))
        .count();
    let frames = body_named(side, &["AssistSummaryFrame"])?;
    if side_text
        .iter()
        .filter(|n| n.under("AssistSummaryFrame"))
        .count()
        != frames.len()
    {
        return Err(unavailable("Assist. summary includes unowned text"));
    }
    if title_count == 0 && frames.is_empty() {
        return Ok(Vec::new());
    }
    let bottom = unique(body_named(side, &["BottomFrame"])?, "Assist. summary owner")?;
    label(
        &visible_owned(ns, &bottom),
        "SummaryText",
        locale.summary_title,
    )?;
    let list = unique(
        body_named(&bottom, &["SummaryListFrame"])?,
        "Assist. summary list",
    )?;
    if title_count != 1 || frames.iter().any(|f| !list.contains(f)) || !independent(&frames) {
        return Err(unavailable(
            "Assist. summary text has ambiguous frame ownership",
        ));
    }
    let list_text = visible_owned(ns, &list);
    let mut values = Vec::new();
    for frame in &frames {
        let n = unique(
            list_text
                .iter()
                .copied()
                .filter(|n| {
                    frame.contains(n)
                        && n.name.as_deref() == Some("text")
                        && n.under("AssistSummaryFrame")
                })
                .collect(),
            "visible text bound to the Assist. summary frame",
        )?;
        let s = content(n).ok_or_else(|| unavailable("Assist. summary paragraph is blank"))?;
        values.push((n.path.clone(), s));
    }
    if list_text
        .iter()
        .filter(|n| n.name.as_deref() == Some("text") && n.under("AssistSummaryFrame"))
        .count()
        != values.len()
    {
        return Err(unavailable("Assist. summary includes unowned text"));
    }
    values.sort_by(|l, r| l.0.cmp(&r.0));
    Ok(values)
}

fn independent(frames: &[Element]) -> bool {
    frames.iter().enumerate().all(|(i, f)| {
        frames[i + 1..]
            .iter()
            .all(|other| f.path != other.path && !f.contains(other) && !other.contains(f))
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Side {
    path: String,
    heading: &'static str,
    heading_path: String,
    rows: Vec<Row>,
    summary: Vec<(String, String)>,
}

fn read(section: &Element, locale: &Locale) -> R<Vec<Side>> {
    let frames = body_named(section, &[SIDE])?;
    if frames.len() != 2 || !independent(&frames) {
        return Err(unavailable(
            "expected two independent visible Assist. panels",
        ));
    }
    // A report may share the screen with a very large portal; never scan all SIText.
    let ns = texts(section)?;
    let mut sides = Vec::new();
    for heading in locale.headings {
        let mut matches = Vec::new();
        for f in &frames {
            let headings: Vec<_> = visible_owned(&ns, f)
                .into_iter()
                .filter(|n| n.name.as_deref() == Some("HeaderText"))
                .collect();
            let header = unique(headings, "Assist. panel header")?;
            if !header.under(SIDE) {
                return Err(unavailable(
                    "Assist. heading is not bound to its visible panel",
                ));
            }
            if ui::plain(header).as_deref() == Some(heading) {
                matches.push((f, header));
            }
        }
        let (f, header) = unique(matches, heading)?;
        let owned = visible_owned(&ns, f);
        // An optional map caption can corroborate locale. Its unlabelled
        // spatial values are never type counts or a source of totals.
        if owned
            .iter()
            .any(|n| n.name.as_deref() == Some("AssistAreastext"))
        {
            label(&owned, "AssistAreastext", locale.areas_title)?;
        }
        sides.push(Side {
            path: f.path.clone(),
            heading,
            heading_path: header.path.clone(),
            rows: type_rows(f, &ns, locale)?,
            summary: summary(f, &ns, locale)?,
        });
    }
    Ok(sides)
}

pub(super) fn read_if_active(
    root: &Element,
    ids: &[&str],
    tab: Option<&team_analysis::ActiveTab>,
) -> R<Option<Value>> {
    let Some(tab) = tab else {
        return Ok(None);
    };
    let Some(section) = active_section(root)? else {
        return Ok(None);
    };
    let locale = match tab.title.as_str() {
        "Análise dos Golos" => &PT,
        "Goal Analysis" => &EN,
        _ => {
            return Err(unavailable(
                "selected Assist. analysis presentation is not captured; tab left unchanged",
            ));
        }
    };
    let confirm = || {
        let now = panel(ids)?;
        if now.path == root.path
            && now.name == root.name
            && team_analysis::active_tab(&now, OUTER)?.as_ref() == Some(tab)
            && active_section(&now)?.is_some_and(|s| s.path == section.path)
        {
            Ok(())
        } else {
            Err(unavailable(
                "Assist. report or visible pane changed while reading",
            ))
        }
    };
    let first = read(&section, locale)?;
    confirm()?;
    ui::pause();
    confirm()?;
    let second = read(&section, locale)?;
    confirm()?;
    if first != second {
        return Err(unavailable(
            "Assist. panel owners or observed content changed while reading",
        ));
    }
    // Neither document order nor the wording "Finalização" establishes canonical
    // assists-for/against ownership. Keep the two visible headings verbatim.
    let panels: Vec<_> = second
        .into_iter()
        .map(|s| {
            let rows: Vec<_> = s
                .rows
                .into_iter()
                .map(|r| json!({"label":r.label,"count":r.count}))
                .collect();
            let summary: Vec<_> = s.summary.into_iter().map(|(_, text)| text).collect();
            json!({"heading":s.heading, "types":rows, "summary":summary})
        })
        .collect();
    Ok(Some(json!({
        "analysis_tab":tab.title,
        "analysis_assist_panels":panels,
        "sections":{},
        "not_rendered":SECTIONS.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        "scope":"visible_assist_type_panels",
    })))
}

#[cfg(test)]
mod tests;
