//! Read a physically identified and already-selected next-opponent overview.
use super::{
    Element, R, SECTIONS, Value, checked_goal_tab, content, inside_report_body, json, named, panel,
    team_analysis, texts, ui, unavailable, unique, verify_opponent_readback_root, visible,
};
use std::collections::BTreeSet;

const OVERVIEW: &str = "Overview";
const BODY: &str = "Overview-Content";
const MATCH: &str = "MatchInfoFrame";
const CLUB: &str = "TeamNameContent";

#[derive(Debug, PartialEq, Eq)]
struct Anchor {
    path: String,
    name: Option<String>,
    ancestors: Vec<String>,
}

impl From<&Element> for Anchor {
    fn from(el: &Element) -> Self {
        Self {
            path: el.path.clone(),
            name: el.name.clone(),
            ancestors: el.ancestors.clone(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Owners {
    body: Anchor,
    next_match: Anchor,
    club: Anchor,
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    owners: Owners,
    club_texts: Vec<(String, String)>,
    overview: Value,
}

fn owners(root: &Element) -> R<(Element, Owners)> {
    let body = unique(
        named(root, &[BODY])?
            .into_iter()
            .filter(inside_report_body)
            .collect(),
        "bound content owner in the selected Overview",
    )?;
    let next_match = unique(
        named(&body, &[MATCH])?
            .into_iter()
            .filter(|n| {
                inside_report_body(n)
                    && n.under(BODY)
                    // Both names are present in the captured subtree.
                    && n.under("UpcommingMatch")
                    && n.under("UpcomingMatch")
            })
            .collect(),
        "next match information owner in the selected Overview",
    )?;
    let club = unique(
        named(&next_match, &[CLUB])?
            .into_iter()
            .filter(|n| inside_report_body(n) && n.under(MATCH) && n.under("TeamOverviewBlock"))
            .collect(),
        "rendered opponent's name owner inside the next match",
    )?;
    let owners = Owners {
        body: (&body).into(),
        next_match: (&next_match).into(),
        club: (&club).into(),
    };
    Ok((body, owners))
}

fn contains(path: &str, n: &Element) -> bool {
    n.path
        .strip_prefix(path)
        .is_some_and(|tail| tail.starts_with('/'))
}

fn capture(root: &Element) -> R<Snapshot> {
    let (body, owners) = owners(root)?;
    // No whole-report parse: hidden, detached and outgoing analysis siblings
    // must not provide the selected overview's optional fields.
    let visible = texts(&body)?
        .into_iter()
        .filter(|n| {
            body.contains(n)
                && inside_report_body(n)
                && (!n.under(MATCH) || contains(&owners.next_match.path, n))
                && (!n.under(CLUB) || contains(&owners.club.path, n))
        })
        .collect::<Vec<_>>();
    let club_texts: Vec<_> = visible
        .iter()
        .filter(|n| contains(&owners.club.path, n) && n.under(CLUB) && n.under(MATCH))
        .filter_map(|n| content(n).map(|t| (n.path.clone(), t)))
        .collect();
    if !(1..=2).contains(&club_texts.len())
        || club_texts
            .iter()
            .map(|(p, _)| p)
            .collect::<BTreeSet<_>>()
            .len()
            != club_texts.len()
    {
        return Err(unavailable(
            "the selected Overview has no verifiable opponent name and standing",
        ));
    }
    let overview = crate::game::opposition::parse_overview(&visible);
    if overview["next_match"]["opponent"].as_str() != Some(&club_texts[0].1) {
        return Err(unavailable(
            "the selected Overview does not identify the displayed next opponent",
        ));
    }
    Ok(Snapshot {
        owners,
        club_texts,
        overview,
    })
}

fn selected_control(root: &Element, tab: &team_analysis::ActiveTab) -> R<Anchor> {
    let path = tab.path();
    let control = unique(
        visible(json!({"name":"navigation-tab-default-default","type":"SIButton","under":path}))?
            .into_iter()
            .filter(|n| {
                n.path == path
                    && root.contains(n)
                    && n.enabled
                    && n.under(OVERVIEW)
                    && n.under("TabButtons")
                    && n.under("TeamReport")
                    && !n.under("GenericModalDialog")
                    && !n.under("FloatingElement")
                    && n.classes.iter().any(|c| {
                        c == "navigation-tab-default-default--active-true"
                            || c == "buttongroup__button--active"
                    })
            })
            .collect(),
        "enabled selected Overview button",
    )?;
    Ok((&control).into())
}

pub(super) fn read_if_active(root: &Element, ids: &[&str]) -> R<Option<Value>> {
    let Some(tab) = team_analysis::active_tab(root, OVERVIEW)? else {
        return Ok(None);
    };
    if !matches!(tab.title.as_str(), "Overview" | "Visão geral") {
        return Ok(None);
    }
    let control = selected_control(root, &tab)?;
    let confirm = || {
        let now = panel(ids)?;
        verify_opponent_readback_root(root, &now)?;
        if team_analysis::active_tab(&now, OVERVIEW)?.as_ref() != Some(&tab)
            || checked_goal_tab(&now)?.is_some()
            || selected_control(&now, &tab)? != control
        {
            return Err(unavailable(
                "Overview selection changed while reading; tab left unchanged",
            ));
        }
        Ok(now)
    };
    let first = capture(root)?;
    confirm()?;
    ui::pause();
    let second = capture(&confirm()?)?;
    if first != second || owners(&confirm()?)?.1 != second.owners {
        return Err(unavailable(
            "Overview opponent or visible fields changed while reading; tab left unchanged",
        ));
    }
    Ok(Some(json!({
        "analysis_tab":tab.title,
        "scope":"visible_opponent_overview",
        "overview":second.overview,
        "sections":{},
        "not_rendered":SECTIONS.iter().map(|(key,_)|*key).collect::<Vec<_>>(),
    })))
}

#[cfg(test)]
mod tests;
