//! Exact rendered Set Piece Analysis preferences and prose. No navigation or inferred tile data.
use super::{
    Element, R, SECTIONS, Value, content, json, named, panel, team_analysis, texts, ui,
    unavailable, unique,
};
use std::collections::{BTreeMap, BTreeSet};

const TAB: &str = "SetPieceAnalysis";
const PANE: &str = "SetPieceAnalysis-Content";
const PREFERENCES: &str = "ManagerSetPiecePreference";
const INSIGHTS: &str = "SetPieceDataInsights";
struct Locale {
    tab: &'static str,
    preferences_title: &'static str,
    insights_title: &'static str,
    attacking_title: &'static str,
    defensive_title: &'static str,
    labels: [&'static str; 7],
}

const EN: Locale = Locale {
    tab: "Set Piece Analysis",
    preferences_title: "Set Piece Preferences",
    insights_title: "Data Insights",
    attacking_title: "Attacking",
    defensive_title: "Defensive",
    labels: [
        "Delivery",
        "Aim For",
        "Attacking Numbers",
        "Defending Posts",
        "Defensive Numbers",
        "Defensive Marking",
        "Defensive Line",
    ],
};
const PT: Locale = Locale {
    tab: "Análise das Bolas Paradas",
    preferences_title: "Preferências nas Bolas Paradas",
    insights_title: "Análises de Dados",
    attacking_title: "Ofensivo",
    defensive_title: "Defensivo",
    labels: [
        "Distribuição",
        "Endereçar",
        "Número de Avançados",
        "Defesa dos Postes",
        "Número de Defesas",
        "Marcação Defensiva",
        "Linha defensiva",
    ],
};

fn reject_foreign_labels(
    ns: &[&Element],
    foreign: impl IntoIterator<Item = &'static str>,
) -> R<()> {
    for label in foreign {
        if ns
            .iter()
            .any(|n| n.name.as_deref() == Some("text") && ui::plain(n).as_deref() == Some(label))
        {
            return Err(unavailable(
                "set piece analysis contains mixed PT/EN labels",
            ));
        }
    }
    Ok(())
}

fn in_body(node: &Element) -> bool {
    ![
        "TabButtons",
        "ReportHeader",
        "FloatingElement",
        "GenericModalDialog",
    ]
    .iter()
    .any(|owner| node.under(owner))
}

fn owner(root: &Element, role: &str) -> R<Element> {
    unique(
        named(root, &[role])?.into_iter().filter(in_body).collect(),
        role,
    )
}

fn parent(path: &str) -> R<&str> {
    path.rsplit_once('/')
        .map(|(up, _)| up)
        .ok_or_else(|| unavailable("set piece analysis element has no identifiable parent"))
}

fn heading<'a>(ns: &'a [&Element], heading: &str) -> R<&'a Element> {
    unique(
        ns.iter()
            .copied()
            .filter(|n| {
                n.name.as_deref() == Some("text") && ui::plain(n).as_deref() == Some(heading)
            })
            .collect(),
        heading,
    )
}

#[derive(Debug, PartialEq, Eq)]
struct Preference {
    frame: String,
    label: String,
    value: String,
}

fn preferences(
    root: &Element,
    ns: &[&Element],
    locale: &Locale,
    other: &Locale,
) -> R<Vec<Preference>> {
    reject_foreign_labels(
        ns,
        other.labels.into_iter().chain([other.preferences_title]),
    )?;
    heading(ns, locale.preferences_title)?;
    let frames = named(root, &["Frame"])?;
    let mut groups = [BTreeSet::new(), BTreeSet::new()];
    let mut rows = BTreeSet::new();
    let mut result = Vec::new();
    for (i, label) in locale.labels.iter().enumerate() {
        let n = heading(ns, label)?;
        let frame = n
            .path
            .strip_suffix("/0")
            .ok_or_else(|| unavailable("set piece preference label is not in its captured slot"))?;
        unique(
            frames
                .iter()
                .filter(|f| f.path == frame && in_body(f))
                .collect(),
            "set piece preference Frame",
        )?;
        if !rows.insert(frame) {
            return Err(unavailable("set piece preferences reuse one row"));
        }
        groups[usize::from(i >= 3)].insert(parent(frame)?);
        let value_path = format!("{frame}/1/0");
        let value = unique(
            ns.iter()
                .filter(|n| n.path == value_path && n.name.as_deref() == Some("text"))
                .collect(),
            "value in set piece preference Frame",
        )?;
        let value =
            content(value).ok_or_else(|| unavailable("set piece preference value is blank"))?;
        if locale.labels.contains(&value.as_str()) {
            return Err(unavailable("set piece preference value is another label"));
        }
        result.push(Preference {
            frame: frame.to_owned(),
            label: (*label).to_owned(),
            value,
        });
    }
    let attacking = unique(
        groups[0].iter().copied().collect(),
        "attacking preference group",
    )?;
    let defending = unique(
        groups[1].iter().copied().collect(),
        "defensive preference group",
    )?;
    if attacking == defending || parent(attacking)? != parent(defending)? {
        return Err(unavailable(
            "set piece preference groups are not separate siblings",
        ));
    }
    Ok(result)
}

#[derive(Debug, PartialEq, Eq)]
struct DirectionalInsights {
    heading_path: String,
    list: String,
    values: BTreeMap<u16, String>,
}

fn insight_list(
    ns: &[&Element],
    heading: &Element,
    heading_slot: &str,
    list_slot: &str,
    expected_rows: usize,
) -> R<DirectionalInsights> {
    let group = heading
        .path
        .strip_suffix(heading_slot)
        .ok_or_else(|| unavailable("set piece insight heading is not in its captured slot"))?;
    let list = format!("{group}{list_slot}/");
    let mut values = BTreeMap::new();
    for row in ns
        .iter()
        .filter(|n| n.name.as_deref() == Some("InsightsText"))
    {
        let Some(relative) = row.path.strip_prefix(&list) else {
            continue;
        };
        // One rendered prose record per observed list-row binding. Do not zip lists,
        // infer direction by display order, or obtain values from neighboring tiles.
        let index = relative
            .strip_prefix("0/0/0/0/0/")
            .and_then(|path| path.strip_suffix("/0/0/0/1"))
            .and_then(|slot| slot.parse::<u16>().ok().filter(|i| i.to_string() == slot))
            .ok_or_else(|| {
                unavailable("set piece prose is not in its captured list-row binding")
            })?;
        let value = content(row).ok_or_else(|| unavailable("set piece prose is blank"))?;
        if values.insert(index, value).is_some() {
            return Err(unavailable("duplicate set piece insight row"));
        }
    }
    if values.len() != expected_rows {
        return Err(unavailable(
            "set piece prose list does not match the captured layout",
        ));
    }
    Ok(DirectionalInsights {
        heading_path: heading.path.clone(),
        list,
        values,
    })
}

fn insights(
    ns: &[&Element],
    locale: &Locale,
    other: &Locale,
) -> R<(DirectionalInsights, DirectionalInsights)> {
    reject_foreign_labels(
        ns,
        [
            other.insights_title,
            other.attacking_title,
            other.defensive_title,
        ],
    )?;
    let title = heading(ns, locale.insights_title)?;
    let attacking = heading(ns, locale.attacking_title)?;
    let defending = heading(ns, locale.defensive_title)?;
    let att_group = parent(&attacking.path)?;
    let def_group = parent(&defending.path)?;
    if att_group == def_group
        || parent(att_group)? != parent(def_group)?
        || att_group != parent(&title.path)?
        || title.path != format!("{att_group}/0")
    {
        return Err(unavailable(
            "set piece insight headings have unconfirmed section owners",
        ));
    }
    let attacking = insight_list(ns, attacking, "/1", "/2", 4)?;
    let defending = insight_list(ns, defending, "/0", "/1", 2)?;
    if ns
        .iter()
        .filter(|n| n.name.as_deref() == Some("InsightsText"))
        .count()
        != attacking.values.len() + defending.values.len()
    {
        return Err(unavailable(
            "set piece prose has no verified directional section",
        ));
    }
    Ok((attacking, defending))
}

#[derive(Debug, PartialEq, Eq)]
struct Capture {
    pane: String,
    preferences_owner: String,
    insights_owner: String,
    preferences: Vec<Preference>,
    attacking: DirectionalInsights,
    defending: DirectionalInsights,
}

fn capture(root: &Element, locale: &Locale, other: &Locale) -> R<Capture> {
    let body = owner(root, PANE)?;
    let preferences_owner = owner(&body, PREFERENCES)?;
    let insights_owner = owner(&body, INSIGHTS)?;
    if preferences_owner.path == insights_owner.path
        || preferences_owner.contains(&insights_owner)
        || insights_owner.contains(&preferences_owner)
    {
        return Err(unavailable(
            "set piece analysis has overlapping content owners",
        ));
    }
    // Query only the active pane. An unrelated screen behind the report can
    // exhaust an unscoped traversal before the report appears.
    let all = texts(&body)?;
    let in_panel = |owner: &Element, name: &str| {
        all.iter()
            .filter(|n| body.contains(n) && owner.contains(n) && n.under(name) && in_body(n))
            .collect::<Vec<_>>()
    };
    let preferences = preferences(
        &preferences_owner,
        &in_panel(&preferences_owner, PREFERENCES),
        locale,
        other,
    )?;
    let (attacking, defending) = insights(&in_panel(&insights_owner, INSIGHTS), locale, other)?;
    Ok(Capture {
        pane: body.path,
        preferences_owner: preferences_owner.path,
        insights_owner: insights_owner.path,
        preferences,
        attacking,
        defending,
    })
}

pub(super) fn read_if_active(root: &Element, ids: &[&str]) -> R<Option<Value>> {
    let Some(tab) = team_analysis::active_tab(root, TAB)? else {
        return Ok(None);
    };
    let (locale, other) = match tab.title.as_str() {
        title if title == EN.tab => (&EN, &PT),
        title if title == PT.tab => (&PT, &EN),
        _ => {
            return Err(unavailable(
                "selected Set Piece Analysis presentation is not captured; tab left unchanged",
            ));
        }
    };
    let confirm = || {
        let now = panel(ids)?;
        if now.path == root.path
            && now.name == root.name
            && team_analysis::active_tab(&now, TAB)?.as_ref() == Some(&tab)
        {
            Ok(())
        } else {
            Err(unavailable(
                "set piece report or selected tab changed while reading",
            ))
        }
    };
    let first = capture(root, locale, other)?;
    confirm()?;
    ui::pause();
    confirm()?;
    let second = capture(root, locale, other)?;
    confirm()?;
    if first != second {
        return Err(unavailable(
            "set piece report owners or content changed while reading",
        ));
    }
    let preferences: Vec<_> = second
        .preferences
        .into_iter()
        .map(|p| json!({"label":p.label,"value":p.value}))
        .collect();
    Ok(Some(json!({
        "analysis_tab":tab.title,
        "set_piece_preferences":preferences,
        "set_piece_insights":{
            "attacking":second.attacking.values.into_values().collect::<Vec<_>>(),
            "defensive":second.defending.values.into_values().collect::<Vec<_>>(),
        },
        "sections":{},
        "not_rendered":SECTIONS.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        "scope":"visible_set_piece_preferences_and_insights",
    })))
}

#[cfg(test)]
mod tests;
