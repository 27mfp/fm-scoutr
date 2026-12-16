//! Scoped PT ExpectedTactic view. Return displayed slot text, not resolved person identities.
use super::{
    Element, R, SECTIONS, Value, content, json, named, panel, team_analysis, texts, ui,
    unavailable, unique, visible,
};

const OUTER: &str = "FormationAnalysis";
const OUTER_BODY: &str = "FormationAnalysis-Content";
const CARD: &str = "TeamReportFormationAnalysis";
const SUBTAB: &str = "ExpectedTactic";
const TAB_TITLE: &str = "Dados Tácticos";
const PANE: &str = "TeamReportExpectedTactics";
const STYLE_SUBTAB: &str = "ExpectedTacticalStyle";
pub(super) const STYLE_PANE: &str = "TeamReportExpectedTacticalStyle";
const PANE_TYPE: &str = "BindableVariableSizedGridElement";
const FIELD: &str = "Frame-panel";
const DESCRIPTION: &str = "ExpectedTacticDescriptionView";
const TABS: [&str; 3] = ["ExpectedFormation", SUBTAB, STYLE_SUBTAB];
const SLOTS: [(&str, &str); 11] = [
    ("GK", "GR"),
    ("DR", "D (D)"),
    ("DCR", "D (C)"),
    ("DCL", "D (C)"),
    ("DL", "D (E)"),
    ("DMR", "MD"),
    ("DML", "MD"),
    ("AMR", "MO (D)"),
    ("AMC", "MO (C)"),
    ("AML", "MO (E)"),
    ("ST", "PL (C)"),
];

fn clear(n: &Element) -> bool {
    !["FloatingElement", "GenericModalDialog", "ReportHeader"]
        .iter()
        .any(|id| n.under(id))
}

fn content_nodes(root: &Element, role: &str) -> R<Vec<Element>> {
    Ok(named(root, &[role])?
        .into_iter()
        .filter(|n| clear(n) && !n.under("TabButtons"))
        .collect())
}

fn active(n: &Element) -> bool {
    n.classes.iter().any(|c| {
        matches!(
            c.as_str(),
            "buttongroup__button--active" | "navigation-tab-default-default--active-true"
        )
    })
}

fn subtab_role(n: &Element) -> Option<&'static str> {
    let matches: Vec<_> = TABS
        .into_iter()
        .filter(|id| n.name.as_deref() == Some(id) || n.under(id))
        .collect();
    if matches.len() == 1 {
        Some(matches[0])
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct View {
    subtab: &'static str,
    pane: &'static str,
    title: &'static str,
}
const TACTICS_VIEW: View = View {
    subtab: SUBTAB,
    pane: PANE,
    title: TAB_TITLE,
};
pub(super) const STYLE_VIEW: View = View {
    subtab: STYLE_SUBTAB,
    pane: STYLE_PANE,
    title: "Estilo Táctico Esperado",
};

#[derive(Debug)]
pub(super) struct Selection {
    pub(super) control: String,
    pub(super) pane: Element,
    pub(super) title: String,
}

struct Signals {
    tactics: Vec<Element>,
    style: Vec<Element>,
    markers: Vec<Element>,
}

fn signals(root: &Element) -> R<Signals> {
    let tactics = content_nodes(root, PANE)?;
    let style = content_nodes(root, STYLE_PANE)?;
    let markers: Vec<_> = named(
        root,
        &[
            "ExpectedFormation",
            SUBTAB,
            STYLE_SUBTAB,
            "navigation-tab-default-default",
        ],
    )?
    .into_iter()
    .filter(|n| clear(n) && n.under("TabButtons") && n.under(CARD) && active(n))
    .collect();
    Ok(Signals {
        tactics,
        style,
        markers,
    })
}

pub(super) fn guard_history(root: &Element) -> R<()> {
    let Signals {
        tactics,
        style,
        markers,
    } = signals(root)?;
    for (view, bodies) in [(TACTICS_VIEW, tactics), (STYLE_VIEW, style)] {
        if !bodies.is_empty() || markers.iter().any(|n| subtab_role(n) == Some(view.subtab)) {
            return Err(unavailable(format!(
                "formation analysis changed to {} while reading historical usage",
                view.subtab
            )));
        }
    }
    Ok(())
}

pub(super) fn selection(root: &Element, view: View) -> R<Option<Selection>> {
    let Signals {
        tactics,
        style,
        markers,
    } = signals(root)?;
    let (bodies, other) = if view.subtab == SUBTAB {
        (tactics, style)
    } else {
        (style, tactics)
    };
    let wanted = markers.iter().any(|n| subtab_role(n) == Some(view.subtab));
    if bodies.is_empty() && !wanted {
        return Ok(None);
    }
    if !other.is_empty() {
        return Err(unavailable(
            "competing formation analysis content panes are visible",
        ));
    }
    let control = unique(markers, "active Formation Analysis subtab")?;
    if subtab_role(&control) != Some(view.subtab) {
        return Err(unavailable(
            "visible expected analysis pane has no matching active subtab",
        ));
    }
    let pane = unique(bodies, "visible expected analysis pane")?;
    let formation = unique(
        content_nodes(root, OUTER_BODY)?,
        "Formation Analysis content",
    )?;
    let card = unique(content_nodes(&formation, CARD)?, "formation analysis card")?;
    if !card.contains(&control)
        || !card.contains(&pane)
        || !pane.under(view.subtab)
        || !pane.under("TabsContent")
        || !pane.under(CARD)
        || !pane.under(OUTER_BODY)
    {
        return Err(unavailable(
            "expected analysis control and pane have different owners",
        ));
    }
    let typed = unique(
        visible(json!({"under":card.path,"name":view.pane,"type":PANE_TYPE}))?
            .into_iter()
            .filter(|n| card.contains(n) && clear(n))
            .collect(),
        "captured typed expected analysis pane",
    )?;
    if typed.path != pane.path {
        return Err(unavailable(
            "expected analysis pane type is not bound to the visible owner",
        ));
    }
    // A selected marker alone is not data; the locale also comes from its own title.
    let title = unique(
        texts(&control)?
            .into_iter()
            .filter(|n| control.contains(n) && clear(n))
            .filter_map(|n| ui::plain(&n))
            .collect(),
        "expected analysis subtab title",
    )?;
    if title != view.title {
        return Err(unavailable(
            "selected expected analysis presentation is not captured; tab left unchanged",
        ));
    }
    Ok(Some(Selection {
        control: control.path,
        pane,
        title,
    }))
}

fn field(n: &Element) -> bool {
    n.name.as_deref() == Some("text")
        && clear(n)
        && !n.under("StrengthWeaknessCell")
        && !n.under("TabButtons")
}

fn slot_text(n: &Element, slot: &Element, slot_id: &str) -> bool {
    slot.contains(n) && field(n) && n.under(slot_id) && n.under(FIELD) && n.under("BindingRoot")
}

#[derive(Debug, PartialEq, Eq)]
struct Slot {
    owner: String,
    common: String,
    slot: &'static str,
    displayed_player: String,
    displayed_position: String,
}

fn read_slot(
    pitch: &Element,
    all: &[Element],
    slot_id: &'static str,
    expected_position: &str,
) -> R<Slot> {
    let slot = unique(
        content_nodes(pitch, slot_id)?,
        "named expected tactics pitch slot",
    )?;
    let owned: Vec<_> = all
        .iter()
        .filter(|n| slot_text(n, &slot, slot_id))
        .collect();
    if owned.len() != 2 {
        return Err(unavailable(
            "expected tactics slot does not contain two owned visible fields",
        ));
    }
    let cell = |suffix: &str| {
        unique(
            owned
                .iter()
                .copied()
                .filter(|n| n.path.ends_with(suffix))
                .collect(),
            "visible expected tactics slot field",
        )
    };
    let name = cell("/1/0")?;
    let pos = cell("/2/0")?;
    let common = name
        .path
        .strip_suffix("/1/0")
        .ok_or_else(|| unavailable("no expected tactics slot binding"))?;
    if pos.path.strip_suffix("/2/0") != Some(common)
        || !common.starts_with(&format!("{}/", slot.path))
    {
        return Err(unavailable(
            "expected tactics name and position do not share one slot binding",
        ));
    }
    let displayed_player =
        content(name).ok_or_else(|| unavailable("visible expected tactics name is missing"))?;
    let displayed_position =
        content(pos).ok_or_else(|| unavailable("visible expected tactics position is missing"))?;
    if displayed_position != expected_position
        || displayed_player == "-"
        || displayed_player == "–"
        || displayed_player == "—"
        || SLOTS
            .iter()
            .any(|(_, position)| *position == displayed_player)
    {
        return Err(unavailable(
            "expected tactics pitch role or player label does not match the captured layout",
        ));
    }
    Ok(Slot {
        owner: slot.path,
        common: common.to_owned(),
        slot: slot_id,
        displayed_player,
        displayed_position,
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Capture {
    pitch: String,
    description: String,
    slots: Vec<Slot>,
    formation: String,
    tactical_note: String,
}

fn read(pane: &Element) -> R<Capture> {
    let pitch = unique(content_nodes(pane, FIELD)?, "expected tactics pitch")?;
    let description = unique(
        content_nodes(pane, DESCRIPTION)?,
        "expected tactics description",
    )?;
    if pitch.path == description.path
        || pitch.contains(&description)
        || description.contains(&pitch)
    {
        return Err(unavailable(
            "expected tactics pitch and description owners overlap",
        ));
    }
    // Scope away unrelated analytics, hover text and the portal behind the report.
    let all = texts(pane)?;
    let pitch_fields = all
        .iter()
        .filter(|n| pitch.contains(n) && field(n) && n.under("BindingRoot") && n.under(FIELD))
        .count();
    if pitch_fields != 2 * SLOTS.len() {
        return Err(unavailable(
            "expected tactics pitch does not have exactly the captured 22 visible fields",
        ));
    }
    let slots: Vec<_> = SLOTS
        .into_iter()
        .map(|(slot, pos)| read_slot(&pitch, &all, slot, pos))
        .collect::<R<_>>()?;
    if slots.iter().enumerate().any(|(i, a)| {
        slots[i + 1..].iter().any(|b| {
            a.owner == b.owner
                || a.owner.starts_with(&format!("{}/", b.owner))
                || b.owner.starts_with(&format!("{}/", a.owner))
        })
    }) {
        return Err(unavailable("expected tactics pitch slot owners overlap"));
    }
    let read_description_field = |suffix: u8| {
        let path = format!("{}/{suffix}", description.path);
        let n = unique(
            all.iter()
                .filter(|n| n.path == path && n.under(DESCRIPTION) && field(n))
                .collect(),
            "observed expected tactics description field",
        )?;
        content(n)
            .ok_or_else(|| unavailable("observed expected tactics description field is blank"))
    };
    let formation = read_description_field(0)?;
    let tactical_note = read_description_field(1)?;
    // The string stays literal; this only rejects a novel widget or a swapped field.
    let shape: Vec<_> = formation
        .split_whitespace()
        .next()
        .unwrap_or("")
        .split('-')
        .collect();
    if shape.len() < 3
        || !shape
            .iter()
            .all(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    {
        return Err(unavailable(
            "expected tactics formation text does not have a displayed formation shape",
        ));
    }
    Ok(Capture {
        pitch: pitch.path,
        description: description.path,
        slots,
        formation,
        tactical_note,
    })
}

pub(super) fn read_if_active(
    root: &Element,
    ids: &[&str],
    tab: &team_analysis::ActiveTab,
) -> R<Option<Value>> {
    let Some(initial) = selection(root, TACTICS_VIEW)? else {
        return Ok(None);
    };
    let confirm = || {
        let now = panel(ids)?;
        if now.path == root.path
            && now.name == root.name
            && team_analysis::active_tab(&now, OUTER)?.as_ref() == Some(tab)
            && selection(&now, TACTICS_VIEW)?.is_some_and(|s| {
                s.pane.path == initial.pane.path
                    && s.control == initial.control
                    && s.title == initial.title
            })
        {
            Ok(())
        } else {
            Err(unavailable(
                "expected tactics report or selected subtab changed while reading",
            ))
        }
    };
    let first = read(&initial.pane)?;
    confirm()?;
    ui::pause();
    confirm()?;
    let second = read(&initial.pane)?;
    confirm()?;
    if first != second {
        return Err(unavailable(
            "expected tactics owners or observed content changed while reading",
        ));
    }
    let lineup: Vec<_> = second.slots.into_iter().map(|s| json!({
        "slot":s.slot, "displayed_player":s.displayed_player, "displayed_position":s.displayed_position,
    })).collect();
    Ok(Some(json!({
        "analysis_tab":tab.title,
        "analysis_subtab":initial.title,
        "analysis_expected_tactic":{"lineup":lineup,"formation":second.formation,"tactical_note":second.tactical_note},
        "sections":{},
        "not_rendered":SECTIONS.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        "scope":"visible_expected_tactics",
    })))
}

#[cfg(test)]
mod tests;
