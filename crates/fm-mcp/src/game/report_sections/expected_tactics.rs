//! Scoped ExpectedTactic views. Return displayed slot text, not resolved person identities.
use super::{
    Element, R, SECTIONS, Value, content, json, named, panel, team_analysis, texts, ui,
    unavailable, unique, visible,
};
use std::collections::{BTreeMap, BTreeSet};

const OUTER: &str = "FormationAnalysis";
const OUTER_BODY: &str = "FormationAnalysis-Content";
const CARD: &str = "TeamReportFormationAnalysis";
const SUBTAB: &str = "ExpectedTactic";
const TAB_TITLE: &str = "Dados Tácticos";
const EN_TITLE: &str = "Tactical Data";
const PANE: &str = "TeamReportExpectedTactics";
const STYLE_SUBTAB: &str = "ExpectedTacticalStyle";
pub(super) const STYLE_PANE: &str = "TeamReportExpectedTacticalStyle";
pub(super) const STYLE_PT_TITLE: &str = "Estilo Táctico Esperado";
pub(super) const STYLE_EN_TITLE: &str = "Expected Tactical Style";
const PANE_TYPE: &str = "BindableVariableSizedGridElement";
const FIELD: &str = "Frame-panel";
const DESCRIPTION: &str = "ExpectedTacticDescriptionView";
const TABS: [&str; 3] = ["ExpectedFormation", SUBTAB, STYLE_SUBTAB];
const LINEUP_SIZE: usize = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Locale {
    Pt,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotLine {
    Gk,
    Defender,
    WingBack,
    Outfield,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PitchSlotSpec {
    id: &'static str,
    en_position: &'static str,
    pt_position: &'static str,
    line: SlotLine,
}

impl PitchSlotSpec {
    fn expected_position(self, locale: Locale) -> &'static str {
        match locale {
            Locale::En => self.en_position,
            Locale::Pt => self.pt_position,
        }
    }
}

/// Complete FM27 `FM.UI.PositionID` pitch slots in canonical back-to-front, right-to-left order.
/// Bind every visible player by its named pitch owner, never by list order or guessed roles.
const PITCH_SLOTS: [PitchSlotSpec; 26] = [
    PitchSlotSpec {
        id: "GK",
        en_position: "GK",
        pt_position: "GR",
        line: SlotLine::Gk,
    },
    PitchSlotSpec {
        id: "DR",
        en_position: "D (R)",
        pt_position: "D (D)",
        line: SlotLine::Defender,
    },
    PitchSlotSpec {
        id: "DCR",
        en_position: "D (C)",
        pt_position: "D (C)",
        line: SlotLine::Defender,
    },
    PitchSlotSpec {
        id: "DC",
        en_position: "D (C)",
        pt_position: "D (C)",
        line: SlotLine::Defender,
    },
    PitchSlotSpec {
        id: "DCL",
        en_position: "D (C)",
        pt_position: "D (C)",
        line: SlotLine::Defender,
    },
    PitchSlotSpec {
        id: "DL",
        en_position: "D (L)",
        pt_position: "D (E)",
        line: SlotLine::Defender,
    },
    PitchSlotSpec {
        id: "WBR",
        en_position: "WB (R)",
        pt_position: "DA (D)",
        line: SlotLine::WingBack,
    },
    PitchSlotSpec {
        id: "DMR",
        en_position: "DM",
        pt_position: "MD",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "DMC",
        en_position: "DM",
        pt_position: "MD",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "DM",
        en_position: "DM",
        pt_position: "MD",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "DML",
        en_position: "DM",
        pt_position: "MD",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "WBL",
        en_position: "WB (L)",
        pt_position: "DA (E)",
        line: SlotLine::WingBack,
    },
    PitchSlotSpec {
        id: "MR",
        en_position: "M (R)",
        pt_position: "M (D)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "MCR",
        en_position: "M (C)",
        pt_position: "M (C)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "MC",
        en_position: "M (C)",
        pt_position: "M (C)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "MCL",
        en_position: "M (C)",
        pt_position: "M (C)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "ML",
        en_position: "M (L)",
        pt_position: "M (E)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "AMR",
        en_position: "AM (R)",
        pt_position: "MO (D)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "AMCR",
        en_position: "AM (C)",
        pt_position: "MO (C)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "AMC",
        en_position: "AM (C)",
        pt_position: "MO (C)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "AMCL",
        en_position: "AM (C)",
        pt_position: "MO (C)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "AML",
        en_position: "AM (L)",
        pt_position: "MO (E)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "STR",
        en_position: "ST (C)",
        pt_position: "PL (C)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "ST",
        en_position: "ST (C)",
        pt_position: "PL (C)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "STC",
        en_position: "ST (C)",
        pt_position: "PL (C)",
        line: SlotLine::Outfield,
    },
    PitchSlotSpec {
        id: "STL",
        en_position: "ST (C)",
        pt_position: "PL (C)",
        line: SlotLine::Outfield,
    },
];

fn canonical_slot_key(id: &'static str) -> &'static str {
    match id {
        "DMC" => "DM",
        "STC" => "ST",
        other => other,
    }
}

fn is_known_position_label(text: &str) -> bool {
    PITCH_SLOTS
        .iter()
        .any(|spec| spec.en_position == text || spec.pt_position == text)
}

fn resolve_slot_spec(node: &Element) -> R<(usize, PitchSlotSpec)> {
    let matches: Vec<(usize, PitchSlotSpec)> = node
        .ancestors
        .iter()
        .take_while(|ancestor| ancestor.as_str() != FIELD)
        .filter_map(|ancestor| {
            PITCH_SLOTS
                .iter()
                .enumerate()
                .find(|(_, spec)| spec.id == ancestor.as_str())
                .map(|(idx, spec)| (idx, *spec))
        })
        .collect();
    unique(matches, "known expected tactics pitch slot ancestor")
}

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
    titles: &'static [&'static str],
}
const TACTICS_VIEW: View = View {
    subtab: SUBTAB,
    pane: PANE,
    titles: &[TAB_TITLE, EN_TITLE],
};
pub(super) const STYLE_VIEW: View = View {
    subtab: STYLE_SUBTAB,
    pane: STYLE_PANE,
    titles: &[STYLE_PT_TITLE, STYLE_EN_TITLE],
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

pub(super) fn require_no_expected_view(root: &Element) -> R<()> {
    let Signals {
        tactics,
        style,
        markers,
    } = signals(root)?;
    for (view, bodies) in [(TACTICS_VIEW, tactics), (STYLE_VIEW, style)] {
        if !bodies.is_empty() || markers.iter().any(|n| subtab_role(n) == Some(view.subtab)) {
            return Err(unavailable(format!(
                "formation analysis changed to {} or lost its active marker; tab left unchanged",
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
    if !view.titles.contains(&title.as_str()) {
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
    order: usize,
    line: SlotLine,
    owner: String,
    common: String,
    slot: &'static str,
    displayed_player: String,
    displayed_position: String,
}

fn read_bound_slot(
    pitch: &Element,
    all: &[Element],
    common: &str,
    name: &Element,
    pos: &Element,
    locale: Locale,
) -> R<Slot> {
    let (order, spec) = resolve_slot_spec(name)?;
    let (pos_order, pos_spec) = resolve_slot_spec(pos)?;
    if order != pos_order || spec != pos_spec {
        return Err(unavailable(
            "expected tactics name and position do not share one slot owner",
        ));
    }
    let slot = unique(
        content_nodes(pitch, spec.id)?,
        "named expected tactics pitch slot",
    )?;
    let owned: Vec<_> = all
        .iter()
        .filter(|n| slot_text(n, &slot, spec.id))
        .collect();
    if owned.len() != 2
        || !slot.contains(name)
        || !slot.contains(pos)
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
    if displayed_position != spec.expected_position(locale)
        || displayed_player == "-"
        || displayed_player == "–"
        || displayed_player == "—"
        || is_known_position_label(&displayed_player)
    {
        return Err(unavailable(
            "expected tactics pitch role or player label does not match the captured layout",
        ));
    }
    Ok(Slot {
        order,
        line: spec.line,
        owner: slot.path,
        common: common.to_owned(),
        slot: spec.id,
        displayed_player,
        displayed_position,
    })
}

fn validate_formation_shape(formation: &str, slots: &[Slot]) -> R<()> {
    let token = formation.split_whitespace().next().unwrap_or("");
    let parts: Option<Vec<u8>> = token
        .split(['-', '–', '‑'])
        .map(|part| {
            (part.len() == 1 && part.as_bytes()[0].is_ascii_digit())
                .then(|| part.parse::<u8>().ok().filter(|n| (1..=9).contains(n)))
                .flatten()
        })
        .collect();
    let Some(parts) = parts else {
        return Err(unavailable(
            "expected tactics formation does not match the captured pitch layout",
        ));
    };
    let outfield_sum: u16 = parts.iter().map(|&n| u16::from(n)).sum();
    let Some(&first_line) = parts.first() else {
        return Err(unavailable(
            "expected tactics formation does not match the captured pitch layout",
        ));
    };
    let defenders = slots
        .iter()
        .filter(|s| s.line == SlotLine::Defender)
        .count();
    let wingbacks = slots
        .iter()
        .filter(|s| s.line == SlotLine::WingBack)
        .count();
    let back_line = usize::from(first_line);
    if !(3..=5).contains(&parts.len())
        || outfield_sum != 10
        || (back_line != defenders && back_line != defenders + wingbacks)
    {
        return Err(unavailable(
            "expected tactics formation does not match the captured pitch layout",
        ));
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct Capture {
    pitch: String,
    description: String,
    slots: Vec<Slot>,
    formation: String,
    tactical_note: String,
}

fn read(pane: &Element, locale: Locale) -> R<Capture> {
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
    let pitch_texts: Vec<&Element> = all
        .iter()
        .filter(|n| pitch.contains(n) && field(n) && n.under("BindingRoot") && n.under(FIELD))
        .collect();
    if pitch_texts.len() != 2 * LINEUP_SIZE {
        return Err(unavailable(
            "expected tactics pitch does not have exactly 11 bound visible player slots (22 fields)",
        ));
    }
    let mut bindings: BTreeMap<&str, (Option<&Element>, Option<&Element>)> = BTreeMap::new();
    for node in pitch_texts {
        if let Some(common) = node.path.strip_suffix("/1/0") {
            let entry = bindings.entry(common).or_default();
            if entry.0.replace(node).is_some() {
                return Err(unavailable("duplicate expected tactics player binding"));
            }
        } else if let Some(common) = node.path.strip_suffix("/2/0") {
            let entry = bindings.entry(common).or_default();
            if entry.1.replace(node).is_some() {
                return Err(unavailable("duplicate expected tactics position binding"));
            }
        } else {
            return Err(unavailable(
                "expected tactics pitch field does not match the captured slot binding",
            ));
        }
    }
    if bindings.len() != LINEUP_SIZE {
        return Err(unavailable(
            "expected tactics pitch does not have 11 distinct slot bindings",
        ));
    }
    let mut seen_slots = BTreeSet::new();
    let mut slots = Vec::with_capacity(LINEUP_SIZE);
    for (common, pair) in bindings {
        let (Some(name), Some(pos)) = pair else {
            return Err(unavailable(
                "expected tactics slot does not contain two owned visible fields",
            ));
        };
        let slot = read_bound_slot(&pitch, &all, common, name, pos, locale)?;
        if !seen_slots.insert(canonical_slot_key(slot.slot)) {
            return Err(unavailable("expected tactics pitch repeats a slot"));
        }
        slots.push(slot);
    }
    let gk_count = slots.iter().filter(|s| s.line == SlotLine::Gk).count();
    if gk_count != 1 {
        return Err(unavailable(
            "expected tactics pitch must contain exactly one goalkeeper slot",
        ));
    }
    if slots.iter().enumerate().any(|(i, a)| {
        slots[i + 1..].iter().any(|b| {
            a.owner == b.owner
                || a.owner.starts_with(&format!("{}/", b.owner))
                || b.owner.starts_with(&format!("{}/", a.owner))
        })
    }) {
        return Err(unavailable("expected tactics pitch slot owners overlap"));
    }
    slots.sort_by_key(|s| s.order);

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
    // The string stays literal; this only rejects a novel widget, a swapped field,
    // or a formation whose back-line / outfield counts disagree with the pitch slots.
    validate_formation_shape(&formation, &slots)?;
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
    // Validate the language of the rendered presentation after proving the
    // selected control and pane. These strings are not navigation targets.
    let locale = match (tab.title.as_str(), initial.title.as_str()) {
        ("Análise da Formação", TAB_TITLE) => Locale::Pt,
        ("Formation Analysis", EN_TITLE) => Locale::En,
        _ => {
            return Err(unavailable(
                "expected tactics tab and subtab do not match one captured presentation",
            ));
        }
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
    let first = read(&initial.pane, locale)?;
    confirm()?;
    ui::pause();
    confirm()?;
    let second = read(&initial.pane, locale)?;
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
