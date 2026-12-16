//! Already-selected EN Goal Analysis → Positions. The diagram slots are
//! literal displayed data, not a way to infer goal totals, XI or directions.
use super::{
    Element, GOAL, GOAL_BODY, R, SECTIONS, Value, inside_report_body, json, named, panel,
    team_analysis, texts, ui, unavailable, unique, visible,
};

const SECTION: &str = "PositionSection";
const BUTTON: &str = "PositionsButton";
const ITEM: &str = "PositionsTemplate_Item";
const SLOTS: [&str; 14] = [
    "ST", "AML", "AMC", "AMR", "ML", "MC", "MR", "WBL", "DM", "WBR", "DL", "DC", "DR", "GK",
];

fn marked(n: &Element) -> bool {
    n.classes.iter().any(|c| c == "buttongroup__button--active") || n.is_active_segment()
}

fn prefix(node: &Element, names: &[&str]) -> bool {
    node.ancestors
        .iter()
        .map(String::as_str)
        .take(names.len())
        .eq(names.iter().copied())
}

#[derive(PartialEq)]
struct Selection {
    outer: team_analysis::ActiveTab,
    pane: String,
    section: Element,
}

fn selection(root: &Element) -> R<Option<Selection>> {
    if root.name.as_deref() != Some("TeamReportSite") {
        return Ok(None);
    }
    let sections = named(root, &[SECTION])?;
    let controls = named(root, &[BUTTON])?;
    // The inactive Positions button remains in the other Goal Analysis views.
    // Once either the marker or the pane appears, never use a generic fallback.
    if sections.is_empty() && !controls.iter().any(marked) {
        return Ok(None);
    }
    let outer = team_analysis::active_tab(root, GOAL)?
        .filter(|t| t.title == "Goal Analysis")
        .ok_or_else(|| unavailable("Positions requires the selected English Goal Analysis tab"))?;
    let pane = unique(named(root, &[GOAL_BODY])?, "Goal Analysis content")?;
    let section = unique(sections, "PositionSection")?;
    let button = unique(controls, BUTTON)?;
    let choice = unique(
        visible(json!({"under":pane.path,"type":"SIButton"}))?
            .into_iter()
            .filter(|b| b.under("TabButtons") && marked(b))
            .collect(),
        "selected Goal Analysis segment",
    )?;
    // Both branches must resolve to the *same* inner tab strip/content pair.
    let base = button
        .path
        .strip_suffix("/0/2/0")
        .ok_or_else(|| unavailable("unrecognized Positions control ownership"))?;
    if !inside_report_body(&pane)
        || !inside_report_body(&section)
        || !pane.contains(&section)
        || !prefix(&section, &["TabsContent", GOAL])
        || section.path != format!("{base}/1/2")
        || !pane.contains(&button)
        || !prefix(&button, &["SIStyleSetter_LastTab", "TabButtons", GOAL])
        || !button.under(GOAL_BODY)
        || button.under("GenericModalDialog")
        || button.under("FloatingElement")
        || !button.enabled
        || choice != button
        || !button
            .classes
            .iter()
            .any(|c| c == "buttongroup__button--active")
        || button
            .classes
            .iter()
            .any(|c| c.starts_with("buttons-segmented-button-row-inactive"))
        || !named(&pane, &["GoalsSection", "AssistsSection"])?.is_empty()
    {
        return Err(unavailable(
            "Positions is not the unique selected Goal Analysis pane",
        ));
    }
    let caption = unique(texts(&button)?, "Positions caption")?;
    if caption.path != format!("{}/0", button.path)
        || !prefix(
            &caption,
            &[BUTTON, "SIStyleSetter_LastTab", "TabButtons", GOAL],
        )
        || ui::plain(&caption).as_deref() != Some("Positions")
    {
        return Err(unavailable("unrecognized selected Positions caption"));
    }
    Ok(Some(Selection {
        outer,
        pane: pane.path,
        section,
    }))
}

#[derive(PartialEq)]
struct Diagram {
    heading: String,
    // Preserve physical identities through the second read, never in the response.
    rows: Vec<(String, String, Value)>,
}

fn read(section: &Element) -> R<Vec<Diagram>> {
    let items = named(section, &[ITEM])?;
    let ns = texts(section)?;
    if items.len() != 2 * SLOTS.len()
        || ns.len() != 2 + 2 * items.len()
        || ns
            .iter()
            .any(|n| !inside_report_body(n) || !section.contains(n))
        || items.iter().enumerate().any(|(i, a)| {
            !inside_report_body(a)
                || items[i + 1..]
                    .iter()
                    .any(|b| a.path == b.path || a.contains(b) || b.contains(a))
        })
    {
        return Err(unavailable(
            "expected two complete independent Positions diagrams",
        ));
    }
    let mut panels = Vec::new();
    for (index, title) in ["Scoring", "Conceding"].into_iter().enumerate() {
        let frame = format!("{}/{index}/0/0", section.path);
        let header = unique(
            ns.iter()
                .filter(|n| n.path == format!("{frame}/0/0"))
                .collect(),
            "Positions heading",
        )?;
        if header.name.as_deref() != Some("text")
            || !prefix(header, &["Frame", "Frame", SECTION, "TabsContent", GOAL])
            || header.text.as_deref() != Some(title)
        {
            return Err(unavailable("unrecognized Positions panel heading"));
        }
        let diagram = format!("{frame}/1/");
        let mut rows = Vec::new();
        for slot in SLOTS {
            // The first diagram has an additional named PositionsTemplate.
            // Named ancestors omit unnamed nodes, so resolve the actual item
            // paths instead of turning ancestor indices into path offsets.
            let mut chain = vec![slot];
            if index == 0 {
                chain.push("PositionsTemplate");
            }
            chain.extend(["Frame", SECTION, "TabsContent", GOAL]);
            let item = unique(
                items
                    .iter()
                    .filter(|n| n.path.starts_with(&diagram) && prefix(n, &chain))
                    .collect(),
                "named position item",
            )?;
            chain.splice(..0, ["Frame", "Frame", "TextFrame", ITEM]);
            let label = unique(
                ns.iter()
                    .filter(|n| item.contains(n) && n.name.as_deref() == Some("LabelText"))
                    .collect(),
                "position label",
            )?;
            let value = unique(
                ns.iter()
                    .filter(|n| item.contains(n) && n.name.as_deref() == Some("ValueText"))
                    .collect(),
                "position count",
            )?;
            let pair = label
                .path
                .strip_suffix("/0")
                .ok_or_else(|| unavailable("position label is not in its captured cell"))?;
            if !prefix(label, &chain)
                || label.text.as_deref() != Some(slot)
                || value.path != format!("{pair}/1/0")
            {
                return Err(unavailable(
                    "position label and value do not share the expected slot",
                ));
            }
            chain.insert(0, "ValueFrame");
            if !prefix(value, &chain) {
                return Err(unavailable("position count has a different owner"));
            }
            let count = value
                .text
                .as_deref()
                .and_then(|s| s.parse::<u32>().ok().filter(|v| v.to_string() == s))
                .ok_or_else(|| unavailable("expected a displayed non-negative position count"))?;
            rows.push((
                item.path.clone(),
                label.path.clone(),
                json!({"label":slot,"count":count}),
            ));
        }
        panels.push(Diagram {
            heading: title.into(),
            rows,
        });
    }
    Ok(panels)
}

pub(super) fn read_if_active(root: &Element, ids: &[&str]) -> R<Option<Value>> {
    let Some(current) = selection(root)? else {
        return Ok(None);
    };
    let confirm = || {
        let now = panel(ids)?;
        if now.path != root.path
            || now.name != root.name
            || selection(&now)?.as_ref() != Some(&current)
        {
            return Err(unavailable(
                "Positions report, selection or pane changed while reading",
            ));
        }
        Ok(())
    };
    let first = read(&current.section)?;
    confirm()?;
    ui::pause();
    confirm()?;
    let second = read(&current.section)?;
    confirm()?;
    if first != second {
        return Err(unavailable(
            "Positions owners or displayed values changed while reading",
        ));
    }
    let panels: Vec<_> = second
        .into_iter()
        .map(|d| {
            let positions: Vec<_> = d.rows.into_iter().map(|(_, _, row)| row).collect();
            json!({"heading":d.heading,"positions":positions})
        })
        .collect();
    Ok(Some(json!({
        "analysis_tab":current.outer.title,"analysis_subtab":"Positions",
        "scope":"visible_goal_position_panels","analysis_position_panels":panels,
        "sections":{},"not_rendered":SECTIONS.iter().map(|(key,_)|*key).collect::<Vec<_>>(),
    })))
}

#[cfg(test)]
mod tests;
