//! Captured English Goal Analysis → Goals timing rows, with literal panel headings.
use super::{
    Element, GOAL, R, SECTIONS, Value, content, goal_body, inside_report_body, json, named, panel,
    team_analysis, texts, ui, unavailable, unique, visible,
};
use std::collections::BTreeSet;

const SECTION: &str = "GoalsSection";
const BUTTON: &str = "GoalsButton";
const TEMPLATE: &str = "GoalsTemplate";
const BINS: [&str; 7] = ["1-15", "16-30", "31-45", "46-60", "61-75", "76-90", "90+"];
const OWNER_CHAIN: [&str; 4] = ["Frame", SECTION, "TabsContent", GOAL];
const ROW_CHAIN: [&str; 9] = [
    "Frame",
    "Frame",
    "GoalTimes",
    "GoalTimes",
    TEMPLATE,
    "Frame",
    SECTION,
    "TabsContent",
    GOAL,
];

fn prefix(n: &Element, labels: &[&str]) -> bool {
    n.ancestors
        .iter()
        .map(String::as_str)
        .take(labels.len())
        .eq(labels.iter().copied())
}

fn active(n: &Element) -> bool {
    n.classes.iter().any(|c| c == "buttongroup__button--active") || n.is_active_segment()
}

#[derive(PartialEq)]
struct Selection {
    pane: String,
    button: Element,
    section: Element,
}

fn selection(root: &Element) -> R<Option<Selection>> {
    let controls = named(root, &[BUTTON])?;
    // Legacy Goal Analysis views without the captured active control still use
    // the existing explicit-section path. Never activate this reader by caption.
    if !controls.iter().any(active) {
        return Ok(None);
    }
    let button = unique(controls, BUTTON)?;
    let pane = goal_body(root)?.ok_or_else(|| unavailable("no visible Goal Analysis content"))?;
    let base = button
        .path
        .strip_suffix("/0/0/0")
        .ok_or_else(|| unavailable("unrecognized Goals control ownership"))?;
    let strip = format!("{base}/0");
    let section = unique(named(&pane, &[SECTION])?, SECTION)?;
    let selected = unique(
        visible(json!({"under":strip,"type":"SIButton"}))?
            .into_iter()
            .filter(|n| n.path.starts_with(&format!("{strip}/")) && active(n))
            .collect(),
        "selected Goals subtab control",
    )?;
    if selected != button
        || !button.enabled
        || !pane.contains(&button)
        || !prefix(&button, &["SIStyleSetter_FirstTab", "TabButtons", GOAL])
        || !button.under("GoalAnalysis-Content")
        || button.under("GenericModalDialog")
        || button.under("FloatingElement")
        || !button
            .classes
            .iter()
            .any(|c| c == "buttongroup__button--active")
        || button
            .classes
            .iter()
            .any(|c| c.starts_with("buttons-segmented-button-row-inactive"))
        || !inside_report_body(&section)
        || section.path != format!("{base}/1/0")
        || !prefix(&section, &["TabsContent", GOAL])
        || !named(&pane, &["AssistsSection", "PositionSection"])?.is_empty()
    {
        return Err(unavailable(
            "Goals selection and content have different owners",
        ));
    }
    Ok(Some(Selection {
        pane: pane.path,
        button,
        section,
    }))
}

#[derive(Debug, PartialEq, Eq)]
struct Bucket {
    path: String,
    range: &'static str,
    count: u32,
}

#[derive(Debug, PartialEq, Eq)]
struct Panel {
    template: String,
    heading: &'static str,
    buckets: Vec<Bucket>,
}

fn read(section: &Element) -> R<Vec<Panel>> {
    let templates =
        visible(json!({"under":section.path,"name":TEMPLATE,"type":"TemplateContainer"}))?;
    if templates.len() != 2
        || templates
            .iter()
            .any(|t| !section.contains(t) || !inside_report_body(t) || !prefix(t, &OWNER_CHAIN))
        || templates[0].path == templates[1].path
        || templates[0].contains(&templates[1])
        || templates[1].contains(&templates[0])
    {
        return Err(unavailable(
            "expected two independent visible Goals timing templates",
        ));
    }
    let ns: Vec<_> = texts(section)?
        .into_iter()
        .filter(|n| section.contains(n) && inside_report_body(n))
        .collect();
    if ns
        .iter()
        .filter(|n| n.name.as_deref() == Some("RangeText"))
        .count()
        != 2 * BINS.len()
    {
        return Err(unavailable(
            "expected exactly seven visible time ranges in each Goals panel",
        ));
    }
    let mut panels = Vec::new();
    for template in templates {
        let owner = template
            .path
            .strip_suffix("/2")
            .and_then(|path| {
                path.strip_prefix(&format!("{}/", section.path))
                    .map(|relative| (path, relative))
            })
            .filter(|(_, relative)| matches!(*relative, "0/0/0" | "1/0/0"))
            .map(|(path, _)| path)
            .ok_or_else(|| unavailable("unknown Goals heading/template layout"))?;
        let owner_prefix = format!("{owner}/");
        let heading = unique(
            ns.iter()
                .filter(|n| {
                    n.path.starts_with(&owner_prefix)
                        && !template.contains(n)
                        && matches!(n.text.as_deref(), Some("Scoring" | "Conceding"))
                })
                .collect(),
            "literal phase heading under one Goals panel owner",
        )?;
        let header = match heading.text.as_deref() {
            Some("Scoring") => "Scoring",
            Some("Conceding") => "Conceding",
            _ => return Err(unavailable("unknown Goals panel heading")),
        };
        if heading.path != format!("{owner}/0")
            || heading.name.as_deref() != Some("text")
            || !prefix(heading, &OWNER_CHAIN)
        {
            return Err(unavailable(
                "Goals panel heading does not belong to its own template",
            ));
        }
        let timing = format!("{}/0/2", template.path);
        let timing_prefix = format!("{timing}/");
        let chart: Vec<_> = ns
            .iter()
            .filter(|n| n.path.starts_with(&timing_prefix))
            .collect();
        let title = unique(
            chart
                .iter()
                .copied()
                .filter(|n| n.path == format!("{timing}/0"))
                .collect(),
            "Goals timing chart heading",
        )?;
        if chart.len() != 1 + 2 * BINS.len()
            || title.name.as_deref() != Some("text")
            || title.text.as_deref() != Some("Goal Times")
            || !title.under(TEMPLATE)
        {
            return Err(unavailable("unrecognized Goal Times chart layout"));
        }
        let row_prefix = format!("{timing}/1/0/");
        let mut paths = BTreeSet::new();
        let mut rows = Vec::new();
        for range in BINS {
            let label = unique(
                chart
                    .iter()
                    .copied()
                    .filter(|n| {
                        n.name.as_deref() == Some("RangeText") && n.text.as_deref() == Some(range)
                    })
                    .collect(),
                "time range in one Goals chart",
            )?;
            let row = label
                .path
                .strip_suffix("/1/0")
                .filter(|p| {
                    p.strip_prefix(&row_prefix)
                        .and_then(|p| p.strip_suffix("/0/0/0"))
                        .is_some_and(|p| matches!(p, "0" | "1" | "2" | "3" | "4" | "5" | "6"))
                })
                .ok_or_else(|| unavailable("Goals range is not in its captured row"))?;
            if !prefix(label, &ROW_CHAIN) || !paths.insert(row) {
                return Err(unavailable("Goals range has ambiguous row ownership"));
            }
            let value = unique(
                chart
                    .iter()
                    .copied()
                    .filter(|n| n.path == format!("{row}/0/0/0/0/0/0"))
                    .collect(),
                "count in the same time range row",
            )?;
            if value.name.as_deref() != Some("text") || !prefix(value, &ROW_CHAIN) {
                return Err(unavailable("Goals time count has a different owner"));
            }
            let count = content(value)
                .and_then(|s| s.parse::<u32>().ok().filter(|n| n.to_string() == s))
                .ok_or_else(|| unavailable("Goals time count is not a displayed integer"))?;
            rows.push(Bucket {
                path: row.to_owned(),
                range,
                count,
            });
        }
        panels.push(Panel {
            template: template.path,
            heading: header,
            buckets: rows,
        });
    }
    let mut order = Vec::new();
    for heading in ["Scoring", "Conceding"] {
        let index = panels
            .iter()
            .position(|p| p.heading == heading)
            .ok_or_else(|| {
                unavailable("Goals timing panels lack distinct Scoring and Conceding headings")
            })?;
        order.push(panels.remove(index));
    }
    Ok(order)
}

pub(super) fn read_if_active(
    root: &Element,
    ids: &[&str],
    tab: &team_analysis::ActiveTab,
) -> R<Option<Value>> {
    if tab.title != "Goal Analysis" {
        return Ok(None);
    }
    let Some(current) = selection(root)? else {
        return Ok(None);
    };
    let confirm = || {
        let now = panel(ids)?;
        if now.path == root.path
            && now.name == root.name
            && team_analysis::active_tab(&now, GOAL)?.as_ref() == Some(tab)
            && selection(&now)?.as_ref() == Some(&current)
        {
            Ok(())
        } else {
            Err(unavailable(
                "Goals report, selection or pane changed while reading",
            ))
        }
    };
    let first = read(&current.section)?;
    confirm()?;
    ui::pause();
    confirm()?;
    let second = read(&current.section)?;
    confirm()?;
    if first != second {
        return Err(unavailable(
            "Goals timing owners or displayed counts changed while reading",
        ));
    }
    let panels: Vec<_> = second
        .into_iter()
        .map(|p| {
            let times: Vec<_> = p
                .buckets
                .into_iter()
                .map(|b| json!({"range":b.range,"count":b.count}))
                .collect();
            json!({"heading":p.heading,"times":times})
        })
        .collect();
    Ok(Some(json!({
        "analysis_tab":tab.title,
        "analysis_subtab":"Goals",
        "analysis_goal_timing_panels":panels,
        "sections":{},
        "not_rendered":SECTIONS.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        "scope":"visible_goal_timing_panels",
    })))
}

#[cfg(test)]
mod tests;
