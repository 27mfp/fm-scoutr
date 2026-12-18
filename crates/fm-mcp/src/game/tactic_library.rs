mod captured;
use super::{tactics, ui, visible_actions::*};
use crate::reply::ToolResult;
use serde_json::{Value, json};
use std::collections::BTreeSet;

// Do not call tactic_choose here: it can navigate, and its global SIText
// sample can end before the last occupied slot. Bind a single picker before
// opening its dropdown, then use the same physical owner through read-back.
fn slot_state(owner: &ui::Element) -> R<Option<Value>> {
    let labels = texts(owner)?;
    if labels
        .iter()
        .any(|e| !owner.contains(e) || !e.under("tactics-picker"))
    {
        return Err(unavailable("tactic text outside its picker"));
    }
    let mut numbers = 0;
    let mut names = 0;
    for cell in labels.iter().filter(|e| e.under("active")) {
        if cell.under("number") {
            numbers += 1;
        } else if cell.name.as_deref() == Some("text") && cell.under("text-icon") {
            names += 1;
        }
    }
    if numbers > 1 || names > 1 {
        return Err(unavailable("ambiguous active tactic number or name"));
    }
    let picker = tactics::parse_picker(&labels);
    let Some((active, label)) = picker.active.filter(|(_, label)| !label.trim().is_empty()) else {
        return Ok(None);
    };
    let mut nums = vec![active];
    nums.extend(picker.others.into_iter().map(|(slot, _)| slot));
    nums.sort_unstable();
    let state = json!({
        "slot":active, "tactic":label, "slots":nums, "changed":false,
        "next_step":"Pass slot or name to make another tactic the active one.",
    });
    slots(&state)?;
    Ok(Some(state))
}
fn slot_picker() -> R<Option<ui::Element>> {
    let pickers = visible(json!({"name":"tactics-picker"}))?;
    if pickers.is_empty() {
        return Ok(None);
    }
    unique(pickers, "tactic picker").map(Some)
}
fn current_slot(owner: &ui::Element) -> R<Option<Value>> {
    let Some(now) = slot_picker()? else {
        return Ok(None);
    };
    if now.path != owner.path || now.ancestors != owner.ancestors {
        return Err(unavailable("tactic picker replaced"));
    }
    slot_state(&now)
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
        "duplicate" => copy_destination(before, after).is_some(),
        _ => false,
    }
}
/// One observed addition, no removals, same source. FM can leave the source
/// active; in that case the added slot has a number, *not* a visible name.
fn copy_destination(before: &Value, after: &Value) -> Option<u64> {
    let (b, a) = (slots(before).ok()?, slots(after).ok()?);
    let source = before["slot"].as_u64()?;
    let active = after["slot"].as_u64()?;
    let label = before["tactic"].as_str()?.trim();
    let now = after["tactic"].as_str()?.trim();
    if label.is_empty() || !b.contains(&source) || !b.is_subset(&a) || a.len() != b.len() + 1 {
        return None;
    }
    let dest = *a.difference(&b).next()?;
    // Only the active destination exposes its label; do not treat "Not Attack"
    // as a copy of "Attack", nor switch the active tactic to inspect another slot.
    let numbered_copy = now
        .strip_prefix(label)
        .and_then(|s| s.strip_prefix(" ("))
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| n >= 2);
    // EN/PT captions observed on FM's new active destination.
    let localized_copy = ["Copy of: ", "Cópia de: "]
        .into_iter()
        .any(|prefix| now.strip_prefix(prefix) == Some(label));
    ((active == source && now == label)
        || (active == dest && (now == label || numbered_copy || localized_copy)))
        .then_some(dest)
}
fn picker_snapshot(owner: &ui::Element) -> R<Option<Value>> {
    if floating_menu()?.is_some() || maybe_panel(&["GenericModalDialog"])?.is_some() {
        return Ok(None);
    }
    current_slot(owner)
}
#[derive(PartialEq)]
enum CopyOutcome {
    Destination(u64, Value),
    SelectSource(captured::CopySource),
}

fn same_floating_menu(a: &ui::Element, b: &ui::Element) -> bool {
    a.path == b.path && a.ancestors == b.ancestors
}

fn copy_source_snapshot(
    owner: &ui::Element,
    before: &Value,
    opened: &ui::Element,
    now: &ui::Element,
) -> R<Option<captured::CopySource>> {
    if !same_floating_menu(now, opened) || current_slot(owner)?.as_ref() != Some(before) {
        return Err(unavailable("Copy Tactic menu or active source changed"));
    }
    let source = before["tactic"]
        .as_str()
        .ok_or_else(|| unavailable("no active tactic name for Copy Tactic"))?;
    captured::copy_source(now, source, slots(before)?.len())
}

const DO_NOT_REPEAT_COPY: &str =
    "Do not repeat Copy Tactic. Inspect the visible tactics-picker and any menu/dialog left open.";
fn copy_stop(
    step: &str,
    before: &Value,
    error: crate::reply::ToolError,
) -> crate::reply::ToolError {
    ui::not_confirmed(step, error.message)
        .next(DO_NOT_REPEAT_COPY)
        .with_details(json!({"step":step,"before":before,"verified":false}))
}
const COPY_RECEIPT_STEP: &str = "Copy Tactic: one stable new destination slot";
fn wait_copy(
    owner: &ui::Element,
    before: &Value,
    opened: Option<&ui::Element>,
    require_named_destination: bool,
) -> R<CopyOutcome> {
    let mut previous = None;
    let mut last_observed = None;
    verified(COPY_RECEIPT_STEP, || {
        let outcome = if maybe_panel(&["GenericModalDialog", "DeleteTacticDialog"])?.is_some() {
            return Err(unavailable("unexpected Copy Tactic dialog left untouched"));
        } else if let Some(menu) = floating_menu()? {
            if let Some(opened) = opened {
                copy_source_snapshot(owner, before, opened, &menu)?.map(CopyOutcome::SelectSource)
            } else {
                // Source already dispatched: never inspect another source to retry.
                None
            }
        } else {
            let now = current_slot(owner)?;
            if let Some(n) = &now {
                last_observed = Some(n.clone());
            }
            now.and_then(|n| {
                let d = copy_destination(before, &n)?;
                // After a two-source row dispatch, a bare number (or the bare source
                // title) cannot confirm which source produced the new rendered slot.
                if require_named_destination && (n["slot"] != d || n["tactic"] == before["tactic"])
                {
                    return None;
                }
                Some(CopyOutcome::Destination(d, n))
            })
        };
        if outcome.is_some() && outcome == previous {
            Ok(outcome)
        } else {
            previous = outcome;
            Ok(None)
        }
    })
    .map_err(|e| {
        e.next(DO_NOT_REPEAT_COPY)
            .with_details(json!({"step":COPY_RECEIPT_STEP,"before":before,
        "last_observed":last_observed,"verified":false}))
    })
}

fn copy_receipt(owner: &ui::Element, before: &Value, opened: &ui::Element) -> ToolResult {
    let mut result = wait_copy(owner, before, Some(opened), false)?;
    if let CopyOutcome::SelectSource(expected) = result {
        let exact = || -> R<captured::CopySource> {
            if maybe_panel(&["GenericModalDialog", "DeleteTacticDialog"])?.is_some() {
                return Err(unavailable("unexpected Copy Tactic dialog left untouched"));
            }
            let now =
                floating_menu()?.ok_or_else(|| unavailable("Copy Tactic source menu closed"))?;
            let source = copy_source_snapshot(owner, before, opened, &now)?
                .ok_or_else(|| unavailable("Copy Tactic source menu no longer has a row"))?;
            if source != expected {
                return Err(unavailable(
                    "Copy Tactic source row changed before dispatch",
                ));
            }
            Ok(source)
        };
        // Require two fresh stable observations after the submenu has settled.
        let source = exact()
            .and_then(|_| exact())
            .map_err(|err| copy_stop("verify Copy Tactic source before dispatch", before, err))?;
        let two_sources = source.two_sources();
        captured::press_copy_source(&source, owner, opened, before)
            .map_err(|err| copy_stop("Copy Tactic source dispatch unverified", before, err))?;
        result = wait_copy(owner, before, None, two_sources)?;
    }
    let CopyOutcome::Destination(destination, after) = result else {
        return Err(unavailable("Copy Tactic has no verified new destination"));
    };
    let name = (after["slot"] == destination).then(|| after["tactic"].clone());
    Ok(
        json!({"before":before,"after":after,"changed":true,"verified":true,
        "destination_slot":destination,"destination_name":name,
        "verification_scope":"one new rendered slot after Copy Tactic","tactic_contents_verified":false}),
    )
}
// #270: Clear Slot can finish without a confirmation or bind one after
// the dropdown closes. Never re-open tactics while waiting for the receipt,
// press an unrelated generic modal, or count one transient frame as deletion.
fn clear_receipt(owner: &ui::Element, before: &Value) -> ToolResult {
    const STEP: &str = "Clear Slot: stable removal of the requested slot";
    let mut previous = None;
    let mut last = None;
    let mut confirmed = false;
    let mut blocked_by = None;
    let after = verified(STEP, || {
        if let Some(modal) = maybe_panel(&["GenericModalDialog"])? {
            previous = None;
            blocked_by = Some("GenericModalDialog");
            if confirmed {
                if captured::is_clear_slot_modal(&modal)? {
                    return Ok(None);
                }
                return Err(unavailable("unknown confirmation left untouched"));
            }
            captured::confirm_clear_slot_modal(&modal, owner, before)?;
            confirmed = true;
            return Ok(None);
        }
        let dialogs = visible(json!({"name":"DeleteTacticDialog"}))?;
        if !dialogs.is_empty() {
            previous = None;
            let dialog = unique(dialogs, "Clear Slot confirmation")?;
            blocked_by = Some("DeleteTacticDialog");
            if confirmed {
                return Ok(None);
            }
            // Do not infer identity from a generic Confirm button alone.
            checked_click(|| {
                let current = unique(
                    visible(json!({"name":"DeleteTacticDialog"}))?,
                    "Clear Slot confirmation",
                )?;
                if current.path != dialog.path
                    || picker_snapshot(owner)?.as_ref() != Some(before)
                    || texts(&current)?.iter().filter(|n| {
                        current.contains(n) && ui::plain(n).as_deref() == before["tactic"].as_str()
                    }).count() != 1
                {
                    return Err(unavailable("cannot verify the tactic and picker in this delete dialog"));
                }
                button(&current, &["EventFmxDeleteTacticConfirm"], &["ConfirmButton"])
            })?;
            confirmed = true;
            return Ok(None);
        }
        blocked_by = None;
        let now = picker_snapshot(owner)?;
        if let Some(v) = &now {
            last = Some(v.clone());
        }
        let receipt = now.filter(|v| {
            changed_slot(before, v, "delete", "")
                && v["tactic"].as_str().is_some_and(|s| !s.trim().is_empty())
        });
        let stable = receipt.is_some() && receipt == previous;
        previous = receipt;
        Ok(if stable { previous.clone() } else { None })
    })
    .map_err(|e| e.next(
        "Do not repeat Clear Slot. Inspect the active tactic, visible slot numbers and any remaining confirmation dialog with game_ui_find."
    ).with_details(json!({"step":STEP,"before":before,"last_observed":last,"verified":false,
       "confirmation_sent":confirmed,"blocking_dialog":blocked_by})))?;
    Ok(json!({"before":before,"after":after,"changed":true,"verified":true}))
}

/// FM keeps idle FloatingElements around, and even active tooltips use this
/// host (see internationals::open_menu). Only disregard an empty host or a
/// branch consisting entirely of tooltip labels and their wrappers. Anything
/// else is a potential foreign menu and must block the opener before a write.
fn floating_menu() -> R<Option<ui::Element>> {
    let mut occupied = Vec::new();
    for host in visible(json!({"name":"FloatingElement"}))? {
        // A populated menu can exceed the bridge's 200-node traversal result
        // cap long before it has 200 rows. Classify its controls, not its entire
        // descendant list. A button containing its own tooltip still blocks.
        let mut menu_control = false;
        for kind in ["DropdownRow", "EntryElement", "SIButton"] {
            if !visible(json!({"under":host.path, "type":kind}))?.is_empty() {
                menu_control = true;
                break;
            }
        }
        if menu_control {
            occupied.push(host);
            continue;
        }
        let contents: Vec<_> = visible(json!({"under":host.path}))?
            .into_iter()
            .filter(|n| host.contains(n))
            .collect();
        let tips: Vec<_> = contents
            .iter()
            .filter(|n| n.name.as_deref() == Some("TooltipLabel"))
            .collect();
        let passive = contents
            .iter()
            .all(|n| tips.iter().any(|tip| tip.path == n.path || n.contains(tip)));
        if !passive {
            occupied.push(host);
        }
    }
    if occupied.is_empty() {
        Ok(None)
    } else {
        unique(occupied, "non-tooltip floating menu").map(Some)
    }
}
pub(crate) fn slot(v: &Value) -> ToolResult {
    let action = required(v, "action")?;
    let wanted = v["slot"]
        .as_u64()
        .ok_or_else(|| unavailable("missing active tactic slot"))?;
    let picker = slot_picker()?.ok_or_else(|| unavailable("open tactics before managing slots"))?;
    let old = slot_state(&picker)?.ok_or_else(|| unavailable("no identified active tactic"))?;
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
    if matches!(action, "duplicate" | "delete")
        && (old["tactic"].as_str().is_none_or(|s| s.trim().is_empty())
            || !slots(&old)?.contains(&wanted))
    {
        return Err(unavailable(
            "Copy Tactic and Clear Slot require an identifiable source slot and visible tactic name",
        ));
    }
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
    if action == "duplicate" && slots(&old)?.len() == 2 {
        captured::require_two_source_copy_capability()?;
    }
    let opener = checked_click(|| {
        if floating_menu()?.is_some()
            || maybe_panel(&["GenericModalDialog", "DeleteTacticDialog"])?.is_some()
        {
            return Err(unavailable(
                "close the existing floating menu before managing tactics",
            ));
        }
        if current_slot(&picker)?.as_ref() != Some(&old) {
            return Err(unavailable("active tactic changed before opening its menu"));
        }
        captured::slot_opener(&picker, action)
    });
    if action == "duplicate" {
        opener.map_err(|err| {
            if err.retryable {
                copy_stop("open Copy Tactic menu", &old, err)
            } else {
                err
            }
        })?;
    } else {
        opener?;
    }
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
    let opened = verified("open tactic menu and bind requested action", || {
        let Some(menu) = floating_menu()? else {
            return Ok(None);
        };
        let actions = captured::slot_choices(&menu, events, ids, action)?;
        match actions.len() {
            0 => Ok(None),
            1 => Ok(Some(menu)),
            _ => Err(unavailable(
                "more than one matching tactic action in the open menu",
            )),
        }
    })?;
    let primary = captured::press_item(|| {
        if current_slot(&picker)?.as_ref() != Some(&old) {
            return Err(unavailable("active tactic changed"));
        }
        let current =
            floating_menu()?.ok_or_else(|| unavailable("tactic menu closed before dispatch"))?;
        if current.path != opened.path {
            return Err(unavailable("tactic menu changed before dispatch"));
        }
        if action == "duplicate" {
            if maybe_panel(&["GenericModalDialog", "DeleteTacticDialog"])?.is_some() {
                return Err(unavailable("unexpected Copy Tactic dialog left untouched"));
            }
            captured::require_unexpanded_copy_menu(&current)?;
        }
        unique(
            captured::slot_choices(&current, events, ids, action)?,
            "tactic action",
        )
    });
    if action == "duplicate" {
        // This press may be the entire copy in the older/direct flow.
        primary.map_err(|err| copy_stop("Copy Tactic primary dispatch unverified", &old, err))?;
        return copy_receipt(&picker, &old, &opened);
    }
    primary?;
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
        return clear_receipt(&picker, &old);
    }
    let result = verified("manage tactic slot", || {
        Ok(picker_snapshot(&picker)?.filter(|now| changed_slot(&old, now, action, next)))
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
const TEAM_SHEET: &[&str] = &["FullScreenTeamSelection", "TacticalPlannerTool"];
const NO_PRESETS: &str = "no bound team-selection preset list is visible; the tactics pitch or its Quick Pick button is not proof of a preset manager. Open the saved team selections and inspect their list and action bindings; no preset was changed";

// A single enabled button can carry several actions (e.g. select AND quick
// pick). Matching one of them does not authorize dispatch of the others.
// Keep the typed-panel fallback only for an unbound, explicitly named button.
fn preset_action(root: &ui::Element, event: &str, ids: &[&str]) -> R<ui::Element> {
    let buttons = visible(json!({"under":root.path,"type":"SIButton"}))?;
    let mut candidates = Vec::new();
    for chunk in buttons.chunks(64) {
        let paths: Vec<_> = chunk.iter().map(|b| b.path.clone()).collect();
        let data = super::bridge::ui_bindings(&paths, false)?;
        for b in chunk.iter().filter(|b| b.enabled && root.contains(b)) {
            let named = b.name.as_deref().is_some_and(|id| ids.contains(&id));
            if let Some(data) = &data {
                let invalid = || unavailable("ambiguous or incomplete preset bindings");
                let items = data["items"].as_array().ok_or_else(invalid)?;
                let mut matching = items.iter().filter(|item| item["path"] == b.path);
                let item = matching.next().ok_or_else(invalid)?;
                if matching.next().is_some() {
                    return Err(invalid());
                }
                match item["events"].as_array().ok_or_else(invalid)?.as_slice() {
                    [e] if e["event_name"] == event => {}
                    [] if named => {}
                    _ if named || matches_event(item, &[event]) => return Err(invalid()),
                    _ => continue,
                }
            } else if !named {
                continue;
            }
            candidates.push(b.clone());
        }
    }
    unique(candidates, "unambiguous preset action")
}

/// If controls are rendered inline instead of in a named manager, a matching
/// caption is *not* enough to write. Do not assume a particular skin has them.
/// Only load when the exact, unique row exposes the documented select event
/// (#164) AND a bound current-preset field is already available for read-back.
fn inline_load(name: &str) -> ToolResult {
    let get = || -> R<(String, ui::Element, String)> {
        let sheet = maybe_panel(TEAM_SHEET)?.ok_or_else(|| unavailable(NO_PRESETS))?;
        let current = selected_name(&sheet)?
            .filter(|s| !s.is_empty())
            .ok_or_else(|| unavailable(NO_PRESETS))?;
        let cells = visible(json!({"under":sheet.path,"text":name,"type":"SIText"}))?
            .into_iter()
            .filter(|n| {
                ui::plain(n).as_deref() == Some(name)
                    && !n.under("column-headers")
                    && !n.under("NationLink")
                    && !matches!(
                        n.name.as_deref(),
                        Some("ActiveSelectionName" | "CurrentPresetName" | "TooltipLabel")
                    )
            })
            .collect();
        let cell = unique(cells, "exact rendered preset row label")?;
        let row = row_for(&sheet, &cell)?;
        let pick = preset_action(&row, "EventFmxSelectTeamSelection", &[])?;
        Ok((sheet.path, pick, current))
    };
    let (owner, first, before) = get()?;
    if before == name {
        return Ok(json!({"action":"load","name":name,"verified":true,"changed":false}));
    }
    checked_click(|| {
        let (scope, pick, current) = get()?;
        if scope != owner || pick != first || current != before {
            return Err(unavailable(
                "preset or its owning team sheet changed before load",
            ));
        }
        Ok(pick)
    })?;
    verified("inline team-selection preset", || {
        let Some(sheet) = maybe_panel(TEAM_SHEET)? else {
            return Ok(None);
        };
        Ok((sheet.path == owner && selected_name(&sheet)?.as_deref() == Some(name)).then_some(()))
    })?;
    Ok(json!({"action":"load","name":name,"verified":true,"changed":true}))
}
pub(crate) fn preset(v: &Value) -> ToolResult {
    let action = required(v, "action")?;
    let name = required(v, "name")?;
    if captured::captured_manager()?.is_some() {
        return Err(unavailable(
            "TacticsManageTeamSelection is already open; use its rows for inspection only",
        ));
    }
    let Some(root) = maybe_panel(PRESETS)? else {
        if let Some(sheet) = maybe_panel(TEAM_SHEET)?
            && let Some(dropdown) = captured::quick_pick(&sheet)?
        {
            return captured::preset_from_sheet(&sheet, &dropdown, v, action, name);
        }
        return if action == "load" {
            inline_load(name)
        } else {
            Err(unavailable(NO_PRESETS))
        };
    };
    named_preset(v, action, name, &root)
}
fn named_preset(v: &Value, action: &str, name: &str, root: &ui::Element) -> ToolResult {
    let title = captured::manager_title(root)?;
    let owner = || captured::current_manager(root, title.as_deref());
    let before = captured::manager_names(root)?;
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
    if action == "load" {
        let cur = selected_name(root)?.filter(|s| !s.is_empty()).ok_or_else(|| {
            unavailable("Manage Selection has no bound current selection for read-back; capture its visible rows and actions")
        })?;
        if cur == name {
            return Ok(json!({"action":action,"name":name,"verified":true,"changed":false}));
        }
    }
    let (ev, ids): (&str, &[&str]) = match action {
        "save" => ("EventFmxSaveTeamSelection", &["SaveTeamSelectionButton"]),
        "load" => ("EventFmxSelectTeamSelection", &["LoadTeamSelectionButton"]),
        _ => (
            "EventFmxRenameTeamSelection",
            &["RenameTeamSelectionButton"],
        ),
    };
    checked_click(|| {
        let root = owner()?.ok_or_else(|| unavailable("preset manager no longer visible"))?;
        if captured::manager_names(&root)? != before {
            return Err(unavailable("preset list changed before dispatch"));
        }
        if action == "save" {
            preset_action(&root, ev, ids)
        } else {
            preset_action(
                &target(&root, name)?,
                ev,
                if title.is_some() { &[] } else { ids },
            )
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
    // Compare the entire visible multiset. The right count and target name
    // alone cannot rule out replacement of a different preset during refresh.
    let mut expected = before;
    if action == "rename" {
        expected.retain(|n| n != name); // exact, unique source checked above
    }
    if action != "load" {
        expected.push(new_name.to_owned());
    }
    expected.sort_unstable();
    verified("team selection preset", || {
        let Some(root) = owner()? else {
            return Ok(None);
        };
        let mut xs = captured::manager_names(&root)?;
        xs.sort_unstable();
        let success =
            xs == expected && (action != "load" || selected_name(&root)?.as_deref() == Some(name));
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

#[cfg(test)]
mod live_binding_regressions {
    use super::*;
    use crate::game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake,
    };
    fn server(elements: Vec<Value>) -> ScriptedServer {
        ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            assert_eq!(q["op"], "ui_find", "lookup must not dispatch actions");
            json!({"id":id_of(line),"ok":true,"result":fake::find(&elements,&q)}).to_string()
        })
    }

    #[test]
    fn empty_float_and_tooltip_do_not_hide_or_impersonate_a_menu() {
        for tip in ["Uma dica", "A tooltip"] {
            for mode in 0..4 {
                let mut xs = vec![
                    fake::element("0/17", Some("FloatingElement"), "VisualElement", None, &[]),
                    fake::element("0/18", Some("FloatingElement"), "VisualElement", None, &[]),
                    fake::element("0/18/0", None, "VisualElement", None, &["FloatingElement"]),
                    fake::element(
                        "0/18/0/0",
                        Some("TooltipLabel"),
                        "SIText",
                        Some(tip),
                        &["FloatingElement"],
                    ),
                ];
                if mode == 1 || mode == 3 {
                    xs.push(fake::element(
                        "0/19",
                        Some("FloatingElement"),
                        "VisualElement",
                        None,
                        &[],
                    ));
                    xs.push(fake::element(
                        "0/19/0",
                        None,
                        "DropdownRow",
                        None,
                        &["FloatingElement"],
                    ));
                }
                if mode == 2 || mode == 3 {
                    xs[2]["type"] = json!("SIButton"); // foreign menu with its own hint
                }
                let s = server(xs);
                let _env = BridgeEnv::set(s.addr());
                let menu = floating_menu();
                if mode == 3 {
                    assert!(menu.is_err());
                } else {
                    assert_eq!(
                        menu.unwrap().map(|m| m.path),
                        match mode {
                            1 => Some("0/19".into()),
                            2 => Some("0/18".into()),
                            _ => None,
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn inline_load_requires_the_row_bound_select_event_and_reads_the_new_active_name() {
        for (label, allowed, mixed) in [
            ("Onze titular", true, false),
            ("First eleven", true, false),
            ("First eleven", false, false),
            ("Onze titular", false, true),
        ] {
            let mut selected = false;
            let srv = ScriptedServer::start(move |line| {
                let q: Value = serde_json::from_str(line).unwrap();
                let result = match q["op"].as_str().unwrap() {
                    "ui_find" => fake::find(
                        &[
                            fake::element("0", Some("FullScreenTeamSelection"), "Panel", None, &[]),
                            fake::element(
                                "0/2",
                                Some("CurrentPresetName"),
                                "SIText",
                                Some(if selected { label } else { "B" }),
                                &[],
                            ),
                            fake::element("0/4", Some("TableRow"), "VisualElement", None, &[]),
                            fake::element("0/4/0", Some("text"), "SIText", Some(label), &[]),
                            fake::element("0/4/1", None, "SIButton", None, &[]),
                        ],
                        &q,
                    ),
                    "ui_bindings" => {
                        let mut events = vec![json!({"event_name":
                            if allowed || mixed {"EventFmxSelectTeamSelection"} else {"EventFmxQuickPick"}})];
                        if mixed {
                            events.push(json!({"event_name":"EventFmxQuickPick"}));
                        }
                        json!({"items":[{"path":"0/4/1","events":events}]})
                    }
                    "ui_press" => {
                        assert!(!selected);
                        assert_eq!(q["path"], "0/4/1");
                        selected = true;
                        json!({})
                    }
                    other => panic!("unexpected operation: {other}"),
                };
                json!({"id":id_of(line),"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let output = preset(&json!({"action":"load","name":label}));
            if allowed {
                assert_eq!(output.unwrap()["verified"], true);
                assert_eq!(
                    preset(&json!({"action":"load","name":label})).unwrap()["changed"],
                    false
                );
            } else {
                assert!(output.is_err(), "unexpected load: {output:?}");
            }
            assert_eq!(
                srv.requests()
                    .iter()
                    .filter(|q| q["op"] == "ui_press")
                    .count(),
                usize::from(allowed)
            );
        }
    }

    #[test]
    fn plain_team_sheet_is_not_a_preset_manager_and_quick_pick_is_not_pressed() {
        for name in ["Titulares", "Starting XI"] {
            let s = server(vec![
                fake::element("0/6", Some("FullScreenTeamSelection"), "Panel", None, &[]),
                fake::element(
                    "0/6/1",
                    Some("SpeakToActionsVisible-QuickPick"),
                    "VisualElement",
                    None,
                    &["FullScreenTeamSelection"],
                ),
            ]);
            let _env = BridgeEnv::set(s.addr());
            for cmd in ["load", "save", "rename"] {
                let e = preset(&json!({"action":cmd,"name":name,"new_name":"B"})).unwrap_err();
                assert!(e.message.contains("no bound team-selection preset list"));
            }
        }
    }
}
