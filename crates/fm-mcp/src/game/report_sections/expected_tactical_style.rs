//! The captured PT style page; return only the named style and its directly headed visible lists.
use super::{
    Element, R, SECTIONS, Value, content, expected_tactics, json, panel, team_analysis, texts, ui,
    unavailable, unique,
};

const OUTER: &str = "FormationAnalysis";
const INFO: &str = "/0/0/0/0/0/1/0/0/0/0";
const IP: &str = "CPB - Com posse de bola";
const OOP: &str = "SPB - Sem posse de bola";

#[derive(Debug, PartialEq, Eq)]
struct Capture {
    style: String,
    description: String,
    in_possession: [String; 4],
    out_of_possession: [String; 4],
}

fn read(pane: &Element) -> R<Capture> {
    let elements: Vec<_> = texts(pane)?
        .into_iter()
        .filter(|n| {
            pane.contains(n)
                && ![
                    "FloatingElement",
                    "GenericModalDialog",
                    "TabButtons",
                    "ReportHeader",
                ]
                .iter()
                .any(|id| n.under(id))
        })
        .collect();
    if elements.len() != 12 {
        return Err(unavailable(
            "expected style pane does not match the captured 12 texts",
        ));
    }
    let at = |relative: &str, list: bool| -> R<String> {
        let path = format!("{}{INFO}{relative}", pane.path);
        let n = unique(
            elements
                .iter()
                .filter(|n| {
                    n.path == path
                        && n.name.as_deref() == Some("text")
                        && n.under(expected_tactics::STYLE_PANE)
                        && n.under("Frame")
                        && (!list || n.under("View"))
                })
                .collect(),
            "observed expected style field",
        )?;
        content(n).ok_or_else(|| unavailable("observed expected style field is blank"))
    };
    let style = at("/0", false)?;
    let description = at("/1", false)?;
    if style == IP
        || style == OOP
        || description == IP
        || description == OOP
        || style == description
        || at("/3/0/1", false)? != IP
        || at("/3/2/1", false)? != OOP
    {
        return Err(unavailable(
            "expected style text or physical phase headings do not match",
        ));
    }
    // Both headers share the exact captured branch, each with its own sibling list.
    // The full relative row path proves group ownership, not iteration order.
    let instructions = |list: u8| -> R<[String; 4]> {
        [0, 1, 2, 3]
            .into_iter()
            .map(|row| at(&format!("/3/{list}/0/0/0/{row}/0/0/0/1"), true))
            .collect::<R<Vec<_>>>()?
            .try_into()
            .map_err(|_| {
                unavailable("expected style instruction list does not have four rendered rows")
            })
    };
    Ok(Capture {
        style,
        description,
        in_possession: instructions(1)?,
        out_of_possession: instructions(3)?,
    })
}

pub(super) fn read_if_active(
    root: &Element,
    ids: &[&str],
    tab: &team_analysis::ActiveTab,
) -> R<Option<Value>> {
    let Some(initial) = expected_tactics::selection(root, expected_tactics::STYLE_VIEW)? else {
        return Ok(None);
    };
    let confirm = || {
        let now = panel(ids)?;
        if now.path == root.path
            && now.name == root.name
            && team_analysis::active_tab(&now, OUTER)?.as_ref() == Some(tab)
            && expected_tactics::selection(&now, expected_tactics::STYLE_VIEW)?.is_some_and(|s| {
                s.pane.path == initial.pane.path
                    && s.control == initial.control
                    && s.title == initial.title
            })
        {
            Ok(())
        } else {
            Err(unavailable(
                "expected style report or selected subtab changed while reading",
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
            "expected style owner or observed content changed while reading",
        ));
    }
    Ok(Some(json!({
        "analysis_tab":tab.title,
        "analysis_subtab":initial.title,
        "analysis_expected_tactical_style":{
            "style":second.style,
            "description":second.description,
            "instruction_groups":[
                {"heading":IP,"instructions":second.in_possession},
                {"heading":OOP,"instructions":second.out_of_possession},
            ],
        },
        "sections":{},
        "not_rendered":SECTIONS.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        "scope":"visible_expected_tactical_style",
    })))
}

#[cfg(test)]
mod tests;
