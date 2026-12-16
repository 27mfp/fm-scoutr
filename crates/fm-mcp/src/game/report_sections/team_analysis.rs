//! Read the radar metrics on an already-selected Team Analysis tab (no navigation).
use super::{
    Element, R, SECTIONS, Value, content, json, named, panel, texts, ui, unavailable, unique,
};
use std::collections::{BTreeMap, BTreeSet};

const TAB_BUTTON: &str = "navigation-tab-default-default";
const TAB_TITLE: &str = "navigation-tab-title-text";
const TEAM_ANALYSIS: &str = "TeamAnalysis";
const RADAR: &str = "radar-content";
const GRAPH: &str = "tile-states-spider-graph-large";
const BINDING: &str = "BindingRoot";

fn report_body(n: &Element) -> bool {
    !n.under("ReportHeader")
        && !n.under("TabButtons")
        && !n.under("FloatingElement")
        && !n.under("GenericModalDialog")
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ActiveTab {
    path: String,
    pub(super) title: String,
}

impl ActiveTab {
    pub(super) fn path(&self) -> &str {
        &self.path
    }

    pub(super) fn selects(&self, label: &Element) -> bool {
        label
            .path
            .strip_prefix(&self.path)
            .is_some_and(|suffix| suffix.starts_with('/'))
            && ui::plain(label).as_deref() == Some(self.title.as_str())
    }
}

pub(super) fn active_tab(root: &Element, owner: &str) -> R<Option<ActiveTab>> {
    if root.name.as_deref() != Some("TeamReportSite") {
        return Ok(None);
    }
    let buttons: Vec<_> = named(root, &[TAB_BUTTON])?
        .into_iter()
        .filter(|n| {
            n.under("TabButtons")
                && n.under("TeamReport")
                && !n.under("FloatingElement")
                && !n.under("GenericModalDialog")
                && n.classes.iter().any(|c| {
                    c == "navigation-tab-default-default--active-true"
                        || c == "buttongroup__button--active"
                })
        })
        .collect();
    if !buttons.iter().any(|n| n.under(owner)) {
        return Ok(None);
    }
    let button = unique(buttons, "selected team report tab")?;
    let title = unique(
        named(&button, &[TAB_TITLE])?
            .into_iter()
            .filter(|n| n.under(owner))
            .collect(),
        "selected report tab title",
    )?;
    Ok(Some(ActiveTab {
        path: button.path,
        title: ui::plain(&title)
            .ok_or_else(|| unavailable("selected report tab title is empty"))?,
    }))
}

#[derive(Debug, PartialEq, Eq)]
struct Metric {
    label_path: String,
    label: String,
    value_path: String,
    value: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Radar {
    path: String,
    metrics: BTreeMap<String, Metric>,
}

fn read_radars(root: &Element) -> R<Vec<Radar>> {
    let roots: Vec<_> = named(root, &[RADAR])?
        .into_iter()
        .filter(|n| {
            report_body(n)
                && n.under("states-templates-tile-content")
                && n.under("TileTemplateBindingExpect")
                && n.under("TileBindingExpect")
        })
        .collect();
    // Overview has the same chart component and binding shape, but only one
    // radar in the observed layout. Selection alone can change before content
    // does. Accept only the captured two-radar layout, and still prove each pair.
    if roots.len() != 2 {
        return Err(unavailable(
            "the captured team analysis radar layout is not visible",
        ));
    }
    if roots.iter().enumerate().any(|(i, r)| {
        roots[i + 1..]
            .iter()
            .any(|other| r.path == other.path || r.contains(other) || other.contains(r))
    }) {
        return Err(unavailable("team analysis radars have overlapping owners"));
    }
    roots
        .into_iter()
        .map(|r| {
            let bindings: Vec<_> = named(&r, &[BINDING])?
                .into_iter()
                .filter(|n| report_body(n) && n.under(GRAPH) && n.under(RADAR))
                .collect();
            let unique_paths: BTreeSet<_> = bindings.iter().map(|b| &b.path).collect();
            if unique_paths.len() != bindings.len() {
                return Err(unavailable("radar metric binding paths are ambiguous"));
            }
            let mut cells = BTreeMap::<_, (Vec<_>, Vec<_>)>::new();
            for n in texts(&r)? {
                if !r.contains(&n)
                    || !report_body(&n)
                    || !n.under(GRAPH)
                    || !n.under(BINDING)
                    || n.under("HasPerformanceValue")
                {
                    continue;
                }
                let Some(name @ ("Label" | "Value")) = n.name.as_deref() else {
                    continue;
                };
                let Some(value) = content(&n) else {
                    continue;
                };
                // Wrapper paths, not traversal order, establish the relation. In particular,
                // the trailing performance-verdict label belongs to no metric in this radar.
                let owner = bindings
                    .iter()
                    .filter(|b| b.contains(&n))
                    .max_by_key(|b| b.path.len())
                    .ok_or_else(|| unavailable("radar metric has no verifiable binding owner"))?;
                let row = cells.entry(owner.path.clone()).or_default();
                if name == "Label" {
                    row.0.push((n.path, value));
                } else {
                    row.1.push((n.path, value));
                }
            }
            let mut metrics = BTreeMap::new();
            for (owner, (labels, values)) in cells {
                let (label_path, label) = unique(labels, "label in radar metric binding")?;
                let (value_path, value) = unique(values, "value in radar metric binding")?;
                metrics.insert(
                    owner,
                    Metric {
                        label_path,
                        label,
                        value_path,
                        value,
                    },
                );
            }
            if metrics.len() != 8 {
                return Err(unavailable(
                    "team analysis radar has an unconfirmed metric layout",
                ));
            }
            Ok(Radar {
                path: r.path,
                metrics,
            })
        })
        .collect()
}

pub(super) fn read_if_active(root: &Element, report_ids: &[&str]) -> R<Option<Value>> {
    let Some(tab) = active_tab(root, TEAM_ANALYSIS)? else {
        return Ok(None);
    };
    let confirm = || {
        let now = panel(report_ids)?;
        if now.path == root.path
            && now.name == root.name
            && active_tab(&now, TEAM_ANALYSIS)?.as_ref() == Some(&tab)
        {
            Ok(())
        } else {
            Err(unavailable(
                "team analysis report or selected tab changed while reading",
            ))
        }
    };
    let first = read_radars(root)?;
    confirm()?;
    ui::pause();
    confirm()?;
    let second = read_radars(root)?;
    confirm()?;
    if first != second {
        return Err(unavailable(
            "team analysis radar content changed while reading",
        ));
    }

    let radars: Vec<Value> = second
        .into_iter()
        .map(|r| {
            let metrics: Vec<_> = r
                .metrics
                .into_values()
                .map(|m| json!({"label":m.label,"value":m.value}))
                .collect();
            json!({"metrics":metrics})
        })
        .collect();
    Ok(Some(json!({
        "analysis_tab":tab.title,
        "analysis_radars":radars,
        "sections":{},
        "not_rendered":SECTIONS.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        "scope":"visible_team_analysis_radars",
    })))
}
