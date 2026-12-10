use super::{tactics, ui, visible_actions::*};
use crate::reply::ToolResult;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn slot_state() -> ToolResult {
    tactics::tactic_choose(&json!({}))
}
fn slots(v: &Value) -> R<BTreeSet<u64>> {
    let a = v["slots"]
        .as_array()
        .ok_or_else(|| unavailable("no tactic slot list"))?;
    let s: BTreeSet<_> = a.iter().filter_map(Value::as_u64).collect();
    if s.len() != a.len() || !s.iter().all(|n| (1..=3).contains(n)) {
        return Err(unavailable("invalid tactic slots"));
    }
    Ok(s)
}
fn changed_slot(before: &Value, after: &Value, action: &str, label: &str) -> bool {
    let (Ok(b), Ok(a)) = (slots(before), slots(after)) else {
        return false;
    };
    let Some(old) = before["slot"].as_u64() else {
        return false;
    };
    match action {
        "rename" => b == a && after["slot"] == old && after["tactic"] == label,
        "delete" => {
            b.difference(&a).copied().collect::<Vec<_>>() == [old]
                && a.is_subset(&b)
                && after["slot"].as_u64().is_some_and(|s| a.contains(&s))
        }
        "duplicate" => {
            a.len() == b.len() + 1
                && b.is_subset(&a)
                && after["slot"]
                    .as_u64()
                    .is_some_and(|s| a.contains(&s) && !b.contains(&s))
                && after["tactic"]
                    .as_str()
                    .zip(before["tactic"].as_str())
                    .is_some_and(|(new, old)| !old.is_empty() && new.contains(old))
        }
        _ => false,
    }
}
fn dropdown() -> R<ui::Element> {
    panel(&["FloatingElement"])
}
pub(crate) fn slot(v: &Value) -> ToolResult {
    let action = required(v, "action")?;
    let wanted = v["slot"]
        .as_u64()
        .ok_or_else(|| unavailable("missing active tactic slot"))?;
    let old = slot_state()?;
    if old["slot"] != wanted {
        return Err(unavailable(
            "select that slot with game_tactic_choose first; refusing to manage a different tactic",
        ));
    }
    let next = if action == "rename" {
        required(v, "new_name")?
    } else {
        ""
    };
    if (action == "duplicate" && slots(&old)?.len() >= 3)
        || (action == "delete" && slots(&old)?.len() <= 1)
    {
        return Err(unavailable(
            "not enough spare slots, or this is the only tactic",
        ));
    }
    if action == "rename" && old["tactic"] == next {
        return Ok(json!({"slot":wanted,"verified":true,"changed":false}));
    }
    if !visible(json!({"name":"FloatingElement"}))?.is_empty() {
        return Err(unavailable(
            "close the existing floating menu before managing tactics",
        ));
    }
    let picker = panel(&["tactics-picker"])?;
    let opener = unique(
        named(&picker, &["tactics-picker-focusser"])?,
        "active tactic menu",
    )?;
    click(&opener)?;
    let events: &[&str] = match action {
        "rename" => &["EventFmxRenameTactic"],
        "duplicate" => &["EventFmxDuplicateTactic"],
        "delete" => &["EventFmxDeleteTactic"],
        _ => return Err(unavailable("unknown tactic action")),
    };
    let ids: &[&str] = match action {
        "rename" => &["RenameTacticButton"],
        "duplicate" => &["DuplicateTacticButton"],
        _ => &["DeleteTacticButton"],
    };
    verified("open tactic menu", || {
        Ok((visible(json!({"name":"FloatingElement"}))?.len() == 1).then_some(()))
    })?;
    checked_click(|| {
        if slot_state()? != old {
            return Err(unavailable("active tactic changed"));
        }
        button(&dropdown()?, events, ids)
    })?;
    if action == "rename" {
        let dlg = wait_panel(&["RenameTacticDialog", "RenameTacticPopup"])?;
        fill(
            &dlg,
            next,
            &["EventFmxRenameTacticConfirm"],
            &["ConfirmButton"],
        )?;
    }
    if action == "delete" {
        let pop = visible(json!({"name":"DeleteTacticDialog"}))?;
        if pop.len() == 1 {
            let expected = old["tactic"].as_str().unwrap_or("");
            if expected.is_empty()
                || !texts(&pop[0])?
                    .iter()
                    .any(|n| ui::plain(n).as_deref() == Some(expected))
            {
                return Err(unavailable(
                    "delete dialog does not identify the intended tactic; left open",
                ));
            }
            checked_click(|| {
                button(
                    &pop[0],
                    &["EventFmxDeleteTacticConfirm"],
                    &["ConfirmButton"],
                )
            })?;
        }
    }
    let result = verified("manage tactic slot", || {
        let now = slot_state()?;
        Ok(changed_slot(&old, &now, action, next).then_some(now))
    })?;
    Ok(json!({"before":old,"after":result,"verified":true,"changed":true}))
}
const PRESETS: &[&str] = &[
    "TeamSelectionPresets",
    "TeamSelectionsDropdown",
    "TeamSelectionPresetsMenu",
];
fn named_presets(root: &ui::Element) -> R<Vec<String>> {
    Ok(named(
        root,
        &["preset-name", "TeamSelectionName", "SavedSelectionName"],
    )?
    .iter()
    .filter_map(ui::plain)
    .collect())
}
fn selected_name(root: &ui::Element) -> R<Option<String>> {
    let selected = named(root, &["ActiveSelectionName", "CurrentPresetName"])?;
    if selected.len() > 1 {
        return Err(unavailable("ambiguous selected preset"));
    }
    Ok(selected.first().and_then(ui::plain))
}
fn unique_label(xs: &[String], name: &str) -> bool {
    xs.iter().filter(|s| s.as_str() == name).count() == 1
}
pub(crate) fn preset(v: &Value) -> ToolResult {
    let action = required(v, "action")?;
    let name = required(v, "name")?;
    let root = panel(PRESETS)?;
    let before = named_presets(&root)?;
    let new_name = if action == "rename" {
        required(v, "new_name")?
    } else {
        name
    };
    match action {
        "save" if before.iter().any(|n| n == name) => {
            return Err(unavailable(
                "a preset already has this name; overwrite refused",
            ));
        }
        "rename" if before.iter().any(|n| n == new_name) => {
            return Err(unavailable("the requested new name is in use"));
        }
        "load" | "rename" if !unique_label(&before, name) => {
            return Err(unavailable("preset missing or ambiguous"));
        }
        "save" | "load" | "rename" => {}
        _ => return Err(unavailable("unknown preset action")),
    }
    let (ev, ids): (&[&str], &[&str]) = match action {
        "save" => (&["EventFmxSaveTeamSelection"], &["SaveTeamSelectionButton"]),
        "load" => (
            &["EventFmxSelectTeamSelection"],
            &["LoadTeamSelectionButton"],
        ),
        _ => (
            &["EventFmxRenameTeamSelection"],
            &["RenameTeamSelectionButton"],
        ),
    };
    checked_click(|| {
        let root = panel(PRESETS)?;
        if named_presets(&root)? != before {
            return Err(unavailable("preset list changed before dispatch"));
        }
        if action == "save" {
            button(&root, ev, ids)
        } else {
            button(&target(&root, name)?, ev, ids)
        }
    })?;
    if action != "load" {
        let (dialogs, confirms): (&[&str], &[&str]) = if action == "save" {
            (
                &["SaveTeamSelectionDialog", "TeamSelectionSaveDialog"],
                &["EventFmxSaveTeamSelectionConfirm"],
            )
        } else {
            (
                &["RenameTeamSelectionDialog", "TeamSelectionRenameDialog"],
                &["EventFmxRenameTeamSelectionConfirm"],
            )
        };
        let dlg = wait_panel(dialogs)?;
        fill(&dlg, new_name, confirms, &["ConfirmButton"])?;
    }
    verified("team selection preset", || {
        let Some(root) = maybe_panel(PRESETS)? else {
            return Ok(None);
        };
        let xs = named_presets(&root)?;
        let success = match action {
            "save" => xs.len() == before.len() + 1 && unique_label(&xs, name),
            "rename" => {
                xs.len() == before.len()
                    && unique_label(&xs, new_name)
                    && !xs.iter().any(|s| s == name)
            }
            _ => selected_name(&root)?.as_deref() == Some(name),
        };
        Ok(success.then_some(()))
    })?;
    Ok(json!({"action":action,"name":new_name,"verified":true}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slot_operations_require_specific_postconditions() {
        for label in ["Ataque", "Attack"] {
            let b = json!({"slot":2,"tactic":label,"slots":[1,2]});
            assert!(changed_slot(
                &b,
                &json!({"slot":2,"tactic":"X","slots":[1,2]}),
                "rename",
                "X"
            ));
            assert!(!changed_slot(
                &b,
                &json!({"slot":1,"tactic":"X","slots":[1,2]}),
                "rename",
                "X"
            ));
            assert!(changed_slot(
                &b,
                &json!({"slot":1,"tactic":"Y","slots":[1]}),
                "delete",
                ""
            ));
            assert!(!changed_slot(
                &b,
                &json!({"slot":2,"tactic":label,"slots":[2]}),
                "delete",
                ""
            ));
            assert!(changed_slot(
                &b,
                &json!({"slot":3,"tactic":format!("{label} (2)"),"slots":[1,2,3]}),
                "duplicate",
                ""
            ));
            assert!(!changed_slot(&b, &b, "duplicate", ""));
        }
    }
    #[test]
    fn presets_do_not_guess_homonyms() {
        for label in ["Titulares", "First XI"] {
            assert!(unique_label(&[label.into()], label));
            assert!(!unique_label(&[label.into(), label.into()], label));
        }
    }
}
