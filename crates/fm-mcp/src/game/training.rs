//! Live training screens composed in Rust on the UI bridge primitives (ADR 0011):
//! - `TrainingIntensityCard` (`TrainingScreen` -> "Intensidade de Treino")
//! - `MentoringCard` (`TrainingScreen` -> "Orientar")

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::club::MODAL_DIALOG;
use crate::game::recruitment::same_player;
use crate::game::registration::row_of;
use crate::game::secondary_tabs::open_by_event;
use crate::game::ui::{
    Element, LIST_STEP, LIST_VIEWS, MENU_TRIES, MODAL_TRIES, READ_BACK_TRIES, find, labels,
    not_confirmed, panel_closes, panel_open, panel_opens, pause, plain, poll_for, press,
    read_until, scan_list, scroll_of, settled, shared_segments, shown, shown_labelled,
    strip_markup, wait_for, wait_for_panel,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const TRAINING_SCREEN: &str = "TrainingScreen";
const INTENSITY_CARD: &str = "TrainingIntensityCard";
const MENTORING_CARD: &str = "MentoringCard";
const INDIVIDUAL_TOOL: &str = "TeamIndividualTrainingTool";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const INTENSITY_TAB: &str = "intensidade de treino";
const MENTORING_TAB: &str = "orientar";
const INDIVIDUAL_TAB: &str = "treino individual";
const DETAILED_VIEW_TABS: &str = "DetailedViewTabs";
const SUMMARY_TAB_ANCHOR: &str = "TabList";
const MENTORING_GROUPS_BLOCK: &str = "MentoringGroupsBlock";
const GROUPS_LIST: &str = "groups-list";
const COUNT_FRAME: &str = "CountFrame";
const CREATE_GROUP_BUTTON: &str = "button-base-trailing-icon-label";
const CREATE_GROUP_CLASS: &str = "anchor-mentoringgroupsblock";
const ASK_ASSISTANT_ANCHOR: &str = "ask-assistant-to-assign";

/// Open a child card from `TrainingScreen`'s secondary tabs (`TrainingIntensityCard`,
/// `MentoringCard` or `TeamIndividualTrainingTool`). Uses `SelectSubtabEvent` first, falling back
/// to the translated secondary tab label on older bridges.
fn open_training_card(card_panel: &str, tab_label: &str) -> Result<String, ToolError> {
    if !open_by_event(TRAINING_SCREEN, card_panel)? {
        if !panel_open(TRAINING_SCREEN)? {
            bridge::open_tab(Some(TRAINING_SCREEN))?;
            wait_for_panel(card_panel, TRAINING_SCREEN)?;
            pause();
        }
        let tab = wait_for(card_panel, "the training secondary tab showing", || {
            Ok(
                shown_labelled(json!({"type": "SIText", "limit": 20}), &[tab_label])?
                    .into_iter()
                    .find(|el| el.under(SECONDARY_TABS)),
            )
        })?;
        press(&tab)?;
        wait_for_panel(card_panel, card_panel)?;
        pause();
    }
    find(json!({"name": card_panel, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                card_panel,
                format!("{card_panel} is open but no element carries its name"),
            )
        })
}

/// Read the 5 condition-band rows (`ConditionText` + its `SIDropdown`) on `TrainingIntensityCard`.
fn read_intensity_bands(card: &str) -> Result<Vec<(String, Element, String)>, ToolError> {
    let conds = shown(json!({"name": "ConditionText", "under": card, "limit": 10}))?;
    let dropdowns = shown(json!({"type": "SIDropdown", "under": card, "limit": 10}))?;
    let dd_labels = labels(&dropdowns)?;
    let mut bands = Vec::new();
    for (cond, (dd, label)) in conds.into_iter().zip(dropdowns.into_iter().zip(dd_labels)) {
        let Some(condition) = plain(&cond) else {
            continue;
        };
        let intensity = label.map(|t| strip_markup(&t)).unwrap_or_default();
        bands.push((condition, dd, intensity));
    }
    Ok(bands)
}

/// The `game_training_intensity_read` tool: open `TrainingIntensityCard` and read the automatic
/// training intensity for each physical condition band.
pub fn training_intensity_read(_arguments: &Value) -> ToolResult {
    let card = open_training_card(INTENSITY_CARD, INTENSITY_TAB)?;
    let bands = read_intensity_bands(&card)?;
    let rows: Vec<Value> = bands
        .into_iter()
        .enumerate()
        .map(|(index, (condition, dd, intensity))| {
            json!({
                "index": index,
                "condition": condition,
                "intensity": intensity,
                "enabled": dd.enabled,
            })
        })
        .collect();
    Ok(json!({
        "count": rows.len(),
        "bands": rows,
    }))
}

/// The `game_training_intensity_set` tool: change the automatic training intensity for one
/// condition band (by 0-based `index` or `condition` label) on `TrainingIntensityCard`.
pub fn training_intensity_set(arguments: &Value) -> ToolResult {
    let index = arguments
        .get("index")
        .and_then(Value::as_u64)
        .map(|v| v as usize);
    let condition_arg = arguments
        .get("condition")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let intensity_arg = arguments
        .get("intensity")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "intensity must be a non-empty string",
                "Pass intensity as the option label shown in the dropdown (for example \"Intensidade Normal\", \"Meia Intensidade\", \"Intensidade Dupla\").",
            )
        })?;
    if index.is_none() && condition_arg.is_none() {
        return Err(ToolError::invalid(
            "pass either index (0..4) or condition to identify the band",
            "Call game_training_intensity_read to see each band's index and condition label.",
        ));
    }

    let card = open_training_card(INTENSITY_CARD, INTENSITY_TAB)?;
    let bands = read_intensity_bands(&card)?;
    let chosen_idx = match (index, condition_arg) {
        (Some(i), _) if i < bands.len() => i,
        (Some(i), _) => {
            return Err(ToolError::invalid(
                format!("band index {i} is out of range (0..{})", bands.len()),
                "Call game_training_intensity_read to see the available bands.",
            ));
        }
        (None, Some(want)) => {
            let needle = want.to_lowercase();
            bands
                .iter()
                .position(|(cond, _, _)| {
                    cond.to_lowercase() == needle || cond.to_lowercase().contains(&needle)
                })
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!("no condition band matches {want:?}"),
                        "Pass one of the condition labels returned by game_training_intensity_read.",
                    )
                })?
        }
        (None, None) => unreachable!(),
    };

    let (condition, dropdown, before) = bands[chosen_idx].clone();
    if before.eq_ignore_ascii_case(intensity_arg) {
        return Ok(json!({
            "confirmed": true,
            "changed": false,
            "index": chosen_idx,
            "condition": condition,
            "before": before,
            "after": before,
        }));
    }
    if !dropdown.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the intensity dropdown for {condition:?} is disabled"),
            "Check if the assistant manager controls training.",
        ));
    }

    press(&dropdown)?;
    let options = wait_for(INTENSITY_CARD, "the intensity dropdown opening", || {
        let rows = shown(json!({"type": "DropdownRow", "limit": 20}))?;
        Ok((!rows.is_empty()).then_some(rows))
    })?;
    let option_labels = labels(&options)?;
    let needle = intensity_arg.to_lowercase();
    let matched = options
        .iter()
        .zip(&option_labels)
        .find(|(_, label)| {
            label.as_deref().is_some_and(|t| {
                let clean = strip_markup(t).to_lowercase();
                clean == needle || clean.contains(&needle)
            })
        })
        .map(|(el, _)| el);

    let Some(option_el) = matched else {
        // Close the open dropdown by pressing the row matching `before` so nothing changes.
        let keep = options
            .iter()
            .zip(&option_labels)
            .find(|(_, label)| {
                label
                    .as_deref()
                    .is_some_and(|t| strip_markup(t).eq_ignore_ascii_case(&before))
            })
            .map(|(el, _)| el)
            .or_else(|| options.iter().find(|o| o.enabled));
        if let Some(fallback) = keep {
            let _ = press(fallback);
        }
        let offered: Vec<String> = option_labels
            .into_iter()
            .flatten()
            .map(|t| strip_markup(&t))
            .collect();
        return Err(ToolError::invalid(
            format!("{intensity_arg:?} is not an intensity option for {condition:?}"),
            "Pass one of the listed options.",
        )
        .with_details(json!({ "options": offered })));
    };

    press(option_el)?;
    let (_, after) = read_until(
        READ_BACK_TRIES,
        || {
            Ok(read_intensity_bands(&card)?
                .get(chosen_idx)
                .map(|(_, _, val)| val.clone())
                .unwrap_or_default())
        },
        |after: &String| after.to_lowercase().contains(&needle),
    )?;
    if !after.to_lowercase().contains(&needle) && after == before {
        return Err(not_confirmed(
            INTENSITY_CARD,
            format!(
                "pressed {intensity_arg:?} for {condition:?} but the dropdown still reads {after:?}"
            ),
        ));
    }

    Ok(json!({
        "confirmed": true,
        "changed": after != before,
        "index": chosen_idx,
        "condition": condition,
        "before": before,
        "after": after,
    }))
}

/// The group-name `SIText` elements under `groups-list`, skipping each row's `CountFrame`
/// (`"0/3"`, `"3/3"`).
fn mentoring_group_elements(texts: &[Element]) -> Vec<&Element> {
    texts
        .iter()
        .filter(|el| el.shown && el.under(GROUPS_LIST) && !el.under(COUNT_FRAME))
        .collect()
}

/// The "Create New Mentoring Group" `SIButton` under `MentoringGroupsBlock`.
fn find_create_group_button(buttons: &[Element]) -> Option<&Element> {
    buttons.iter().find(|el| {
        el.shown
            && el.enabled
            && el.under(MENTORING_GROUPS_BLOCK)
            && (el.name.as_deref() == Some(CREATE_GROUP_BUTTON)
                || el.classes.iter().any(|c| c == CREATE_GROUP_CLASS))
    })
}

/// The "Ask <assistant> to assign mentoring groups" `SIButton` under `ask-assistant-to-assign`.
fn find_ask_assistant_button(buttons: &[Element]) -> Option<&Element> {
    buttons
        .iter()
        .find(|el| el.shown && el.enabled && el.under(ASK_ASSISTANT_ANCHOR))
}

/// The shown action button labels on `MentoringCard` (create group and ask assistant).
fn mentoring_action_labels(texts: &[Element]) -> Vec<String> {
    texts
        .iter()
        .filter(|el| {
            el.shown
                && ((el.under(CREATE_GROUP_BUTTON) && el.under(MENTORING_GROUPS_BLOCK))
                    || el.under(ASK_ASSISTANT_ANCHOR))
        })
        .filter_map(plain)
        .collect()
}

fn mentoring_groups(card: &str) -> Result<Vec<String>, ToolError> {
    let texts = shown(json!({"type": "SIText", "under": card, "limit": 200}))?;
    Ok(mentoring_group_elements(&texts)
        .into_iter()
        .filter_map(plain)
        .collect())
}

fn create_mentoring_group(card: &str) -> ToolResult {
    let before = mentoring_groups(card)?;
    let buttons = shown(json!({"type": "SIButton", "under": card, "limit": 50}))?;
    let create = find_create_group_button(&buttons)
        .ok_or_else(|| not_confirmed(MENTORING_CARD, "Create mentoring group is unavailable"))?;
    press(create)?;
    let group = wait_for(MENTORING_CARD, "a new group listed by the game", || {
        Ok(mentoring_groups(card)?
            .into_iter()
            .find(|name| !before.contains(name)))
    })?;
    Ok(json!({"created": true, "group": group, "members_added": 0}))
}

fn delete_mentoring_group(card: &str, name: &str) -> ToolResult {
    let labels = shown(json!({"type": "SIText", "under": card, "limit": 200}))?;
    let mut matching = mentoring_group_elements(&labels)
        .into_iter()
        .filter(|element| plain(element).as_deref() == Some(name));
    let group = matching
        .next()
        .filter(|group| group.enabled)
        .filter(|_| matching.next().is_none())
        .ok_or_else(|| {
            not_confirmed(
                MENTORING_CARD,
                format!("no unique selectable group named {name:?}"),
            )
        })?;
    press(group)?;
    let selection = || -> Result<Option<Element>, ToolError> {
        Ok(
            shown(json!({"name": "group_name", "under": card, "limit": 10}))?
                .into_iter()
                .find(|element| {
                    element.under("frame-mentoring-group")
                        && plain(element).as_deref() == Some(name)
                }),
        )
    };
    wait_for(MENTORING_CARD, "the requested group selected", selection)?;
    let delete = shown(json!({"type": "SIButton", "under": card, "limit": 50}))?
        .into_iter()
        .find(|element| {
            element.enabled
                && element.under("DeleteButton")
                && element.under("frame-mentoring-group")
        })
        .ok_or_else(|| {
            not_confirmed(
                MENTORING_CARD,
                "Delete is unavailable on the selected group",
            )
        })?;
    press(&delete)?;
    wait_for(MENTORING_CARD, "the group removed from the list", || {
        Ok((!mentoring_groups(card)?.iter().any(|group| group == name)).then_some(()))
    })?;
    Ok(json!({"deleted": true, "group": name}))
}

/// Read or manage groups on the live mentoring card.
pub fn mentoring_manage(arguments: &Value) -> ToolResult {
    let ask_assistant = arguments
        .get("ask_assistant")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let create = arguments["create_empty_group"].as_bool().unwrap_or(false);
    let delete = arguments["delete_group"].as_str().map(str::trim);
    if u8::from(create) + u8::from(ask_assistant) + u8::from(delete.is_some()) > 1 {
        return Err(ToolError::invalid(
            "mentoring actions are mutually exclusive",
            "Pass only one mentoring action.",
        ));
    }
    let card = open_training_card(MENTORING_CARD, MENTORING_TAB)?;
    if create {
        return create_mentoring_group(&card);
    }

    if let Some(name) = delete {
        return delete_mentoring_group(&card, name);
    }

    let mut asked = None;
    if ask_assistant {
        let buttons = shown(json!({"type": "SIButton", "under": card, "limit": 50}))?;
        let btn = find_ask_assistant_button(&buttons).ok_or_else(|| {
            not_confirmed(
                MENTORING_CARD,
                "MentoringCard shows no ask-assistant button to assign mentoring groups",
            )
        })?;
        let label = shown(json!({"type": "SIText", "under": btn.path, "limit": 5}))?
            .iter()
            .find_map(plain)
            .unwrap_or_default();
        press(btn)?;
        pause();
        pause();
        asked = Some(label);
    }

    let raw = shown(json!({"type": "SIText", "under": card, "limit": 200}))?;
    let has_groups = !mentoring_group_elements(&raw).is_empty();
    let actions = mentoring_action_labels(&raw);
    let texts: Vec<String> = raw.iter().filter_map(plain).collect();

    Ok(json!({
        "asked_assistant": asked,
        "has_groups": has_groups,
        "actions": actions,
        "texts": texts,
    }))
}

/// One player row of the mentoring group editor: his name, the row's `SelectionCell` and whether
/// its toggle is on.
#[derive(Clone, Debug, PartialEq)]
struct MentoringRow {
    name: String,
    cell: String,
    selected: bool,
}

/// Pair each `SelectionCell` with the name and toggle inside the same row. A row holds its cell
/// first (`.../row/0`) and the player's name after it (`.../row/1/...`).
fn mentoring_rows(cells: &[Element], toggles: &[Element], names: &[Element]) -> Vec<MentoringRow> {
    cells
        .iter()
        .filter_map(|cell| {
            let (row, _) = cell.path.rsplit_once('/')?;
            let prefix = format!("{row}/");
            let name = names
                .iter()
                .find(|el| el.path.starts_with(&prefix) && el.under("player-name-button-template"))
                .and_then(plain)?;
            let selected = toggles
                .iter()
                .any(|toggle| cell.contains(toggle) && toggle.value.as_deref() == Some("true"));
            Some(MentoringRow {
                name,
                cell: cell.path.clone(),
                selected,
            })
        })
        .collect()
}

/// Merge one scrolled view's mentoring rows into `merged`, preserving first-seen order and
/// deduplicating by player name. If an overlapping view shows `selected: true`, that state is
/// preserved.
fn merge_mentoring_rows(merged: &mut Vec<MentoringRow>, view: Vec<MentoringRow>) {
    for row in view {
        if let Some(existing) = merged
            .iter_mut()
            .find(|seen| same_player(&seen.name, &row.name))
        {
            existing.selected |= row.selected;
        } else {
            merged.push(row);
        }
    }
}

/// The scroll view holding the mentoring editor's virtualised player table: the deepest shown
/// `SIScrollView` under `card` containing a shown `SelectionCell` (falling back to a shown
/// `primary-text` under `player-name-button-template`).
fn mentoring_scroll(card: &str) -> Result<Option<String>, ToolError> {
    let cells = shown(json!({"type": "SelectionCell", "under": card, "limit": 60}))?;
    let anchors: Vec<Element> = if !cells.is_empty() {
        cells
    } else {
        shown(json!({"name": "primary-text", "under": card, "limit": 60}))?
            .into_iter()
            .filter(|el| el.under("player-name-button-template"))
            .collect()
    };
    Ok(
        shown(json!({"type": "SIScrollView", "under": card, "limit": 20}))?
            .into_iter()
            .filter(|scroll| anchors.iter().any(|el| scroll.contains(el)))
            .max_by_key(|scroll| scroll.path.len())
            .map(|scroll| scroll.path),
    )
}

/// The editor's currently bound player rows (one scrolled view).
fn read_mentoring_rows(card: &str) -> Result<Vec<MentoringRow>, ToolError> {
    let cells = shown(json!({"type": "SelectionCell", "under": card, "limit": 60}))?;
    let toggles = shown(json!({"type": "Toggle", "under": card, "limit": 60}))?;
    let names = shown(json!({"name": "primary-text", "under": card, "limit": 60}))?;
    Ok(mentoring_rows(&cells, &toggles, &names))
}

/// Read every player row in the mentoring editor by scanning its virtualised scroll view from
/// top to bottom, deduplicating by player name, then resetting the scroll to `0`. Falls back to
/// a single-view read when the editor has no scroll view.
fn read_all_mentoring_rows(card: &str) -> Result<Vec<MentoringRow>, ToolError> {
    let Some(scroll) = mentoring_scroll(card)? else {
        return read_mentoring_rows(card);
    };
    let mut merged = Vec::new();
    scan_list(&scroll, LIST_STEP, LIST_VIEWS, || {
        merge_mentoring_rows(&mut merged, read_mentoring_rows(card)?);
        Ok(None::<()>)
    })?;
    bridge::ui_set_value(&scroll, json!(0))?;
    Ok(merged)
}

/// Scroll the mentoring editor's table until `name`'s row is bound and return it, leaving the
/// scroll at that offset so `row.cell` can be toggled.
fn bind_mentoring_row(card: &str, name: &str) -> Result<Option<MentoringRow>, ToolError> {
    let find_row = || -> Result<Option<MentoringRow>, ToolError> {
        Ok(read_mentoring_rows(card)?
            .into_iter()
            .find(|row| same_player(&row.name, name)))
    };
    match mentoring_scroll(card)? {
        Some(scroll) => scan_list(&scroll, LIST_STEP, LIST_VIEWS, find_row),
        None => find_row(),
    }
}

fn selected_names(rows: &[MentoringRow]) -> Vec<String> {
    rows.iter()
        .filter(|row| row.selected)
        .map(|row| row.name.clone())
        .collect()
}

/// A button of the group editor's bottom panel, found by its template name ("ConfirmButton",
/// "cancel_button"), the same in every language.
fn editor_button(card: &str, anchor: &str) -> Result<Option<Element>, ToolError> {
    Ok(
        shown(json!({"type": "SIButton", "under": card, "limit": 60}))?
            .into_iter()
            .find(|el| el.under(anchor) && el.under("bottom_panel")),
    )
}

fn editor_open(card: &str) -> Result<bool, ToolError> {
    Ok(editor_button(card, "ConfirmButton")?.is_some())
}

/// Press the editor's Cancel and wait until it closes. Cancel keeps the group as it was.
fn cancel_editor(card: &str) -> Result<bool, ToolError> {
    let Some(cancel) = editor_button(card, "cancel_button")? else {
        return Ok(!editor_open(card)?);
    };
    press(&cancel)?;
    Ok(read_until(MENU_TRIES, || editor_open(card), |open| !open)?.0)
}

/// Select the group named `name` in the groups list and open its editor with Edit.
fn edit_mentoring_group(card: &str, name: &str) -> Result<(), ToolError> {
    let labels = shown(json!({"type": "SIText", "under": card, "limit": 200}))?;
    let mut matching = mentoring_group_elements(&labels)
        .into_iter()
        .filter(|el| plain(el).as_deref() == Some(name));
    let group = matching
        .next()
        .filter(|_| matching.next().is_none())
        .ok_or_else(|| {
            ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!("no unique mentoring group named {name:?}"),
                "Pass a group's name as game_mentoring_manage lists it; nothing was changed.",
            )
            .with_details(json!({ "groups": mentoring_groups(card).unwrap_or_default() }))
        })?;
    press(group)?;
    wait_for(MENTORING_CARD, "the requested group selected", || {
        Ok(
            shown(json!({"name": "group_name", "under": card, "limit": 10}))?
                .into_iter()
                .find(|el| el.under("frame-mentoring-group") && plain(el).as_deref() == Some(name)),
        )
    })?;
    let edit = shown(json!({"type": "SIButton", "under": card, "limit": 60}))?
        .into_iter()
        .find(|el| el.enabled && el.under("EditButton") && el.under("frame-mentoring-group"))
        .ok_or_else(|| {
            not_confirmed(MENTORING_CARD, "Edit is unavailable on the selected group")
        })?;
    press(&edit)?;
    wait_for(MENTORING_CARD, "the group editor opening", || {
        Ok(editor_open(card)?.then_some(()))
    })
}

fn same_members(selected: &[String], wanted: &[String]) -> bool {
    selected.len() == wanted.len()
        && wanted
            .iter()
            .all(|want| selected.iter().any(|name| same_player(name, want)))
}

/// The `game_mentoring_group_set` tool: make a mentoring group's members exactly the named
/// players through the group's editor, then Confirm and read the editor back.
pub fn mentoring_group_set(arguments: &Value) -> ToolResult {
    let group = arguments
        .get("group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "group is required",
                "Pass the group's name as game_mentoring_manage lists it.",
            )
        })?;
    let players: Vec<String> = arguments
        .get("players")
        .and_then(Value::as_array)
        .map(|players| {
            players
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if players.is_empty() {
        return Err(ToolError::invalid(
            "players must name at least one player",
            "Pass players as an array of names as the squad list shows them.",
        ));
    }
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let card = open_training_card(MENTORING_CARD, MENTORING_TAB)?;
    // An editor left open (create_empty_group opens one) belongs to whichever group it edits;
    // Cancel keeps that group as it was.
    if editor_open(&card)? && !cancel_editor(&card)? {
        return Err(not_confirmed(
            MENTORING_CARD,
            "the open group editor did not close on Cancel",
        ));
    }
    edit_mentoring_group(&card, group)?;
    let before_rows = read_all_mentoring_rows(&card)?;
    let before = selected_names(&before_rows);
    let missing: Vec<&String> = players
        .iter()
        .filter(|want| !before_rows.iter().any(|row| same_player(&row.name, want)))
        .collect();
    if !missing.is_empty() {
        let shown: Vec<&str> = before_rows.iter().map(|row| row.name.as_str()).collect();
        let closed = cancel_editor(&card)?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the group editor does not list {missing:?}"),
            "Pass players listed by the mentoring group editor (see details.shown). Nothing was changed.",
        )
        .with_details(json!({ "shown": shown, "before": before, "editor_closed": closed })));
    }
    if !confirm || same_members(&before, &players) {
        let closed = cancel_editor(&card)?;
        return Ok(json!({
            "group": group,
            "confirmed": confirm,
            "changed": false,
            "before": before,
            "players": players,
            "editor_closed": closed,
        }));
    }

    // Drop the members not asked for, then add the missing ones, one toggle per row.
    // Re-bind each row before toggling so virtualised rows below the fold are scrolled into view.
    for name in before
        .iter()
        .filter(|name| !players.iter().any(|want| same_player(name, want)))
    {
        if let Some(row) = bind_mentoring_row(&card, name)?.filter(|row| row.selected) {
            bridge::ui_toggle_row(&row.cell, None)?;
            pause();
        }
    }
    for want in players
        .iter()
        .filter(|want| !before.iter().any(|name| same_player(name, want)))
    {
        if let Some(row) = bind_mentoring_row(&card, want)?.filter(|row| !row.selected) {
            bridge::ui_toggle_row(&row.cell, None)?;
            pause();
        }
    }
    let (held, rows) = read_until(
        READ_BACK_TRIES,
        || read_all_mentoring_rows(&card),
        |rows| same_members(&selected_names(rows), &players),
    )?;
    let picked = selected_names(&rows);
    if !held {
        let closed = cancel_editor(&card)?;
        return Err(not_confirmed(
            MENTORING_CARD,
            format!("the editor selects {picked:?}, not {players:?}; Cancel was pressed"),
        )
        .with_details(json!({ "before": before, "editor_closed": closed })));
    }
    let Some(confirm_button) =
        editor_button(&card, "ConfirmButton")?.filter(|button| button.enabled)
    else {
        // The game greys Confirm out for a group it does not take (live 2026-12-04: two players
        // were refused, three accepted).
        let closed = cancel_editor(&card)?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the group editor does not accept {picked:?}: its Confirm is disabled"),
            "Cancel was pressed and nothing changed. Pass a group size the game takes (three \
             players were accepted where two were not).",
        )
        .with_details(json!({ "before": before, "editor_closed": closed })));
    };
    press(&confirm_button)?;
    if !read_until(MENU_TRIES, || editor_open(&card), |open| !open)?.0 {
        return Err(not_confirmed(
            MENTORING_CARD,
            "the group editor stayed open after Confirm",
        ));
    }
    // Read back: open the editor again, read its selection and leave with Cancel.
    edit_mentoring_group(&card, group)?;
    let after = selected_names(&read_all_mentoring_rows(&card)?);
    let closed = cancel_editor(&card)?;
    if !same_members(&after, &players) {
        return Err(not_confirmed(
            MENTORING_CARD,
            format!("after Confirm the group holds {after:?}, not {players:?}"),
        )
        .with_details(json!({ "before": before, "after": after, "editor_closed": closed })));
    }
    Ok(json!({
        "group": group,
        "confirmed": true,
        "changed": true,
        "before": before,
        "after": after,
        "editor_closed": closed,
    }))
}

/// The summary list subtab (`TabList` under `DetailedViewTabs`) on `TeamIndividualTrainingTool`.
fn find_summary_tab(tabs: &[Element]) -> Option<&Element> {
    tabs.iter().find(|el| {
        el.shown && el.enabled && el.under(SUMMARY_TAB_ANCHOR) && el.under(DETAILED_VIEW_TABS)
    })
}

/// Open `TeamIndividualTrainingTool` on its summary list tab (`TabList` under `DetailedViewTabs`)
/// and return `(card, scroll)`.
fn open_individual_summary() -> Result<(String, String), ToolError> {
    let card = open_training_card(INDIVIDUAL_TOOL, INDIVIDUAL_TAB)?;
    let tabs = shown(json!({"name": "navigation-tab-title-text", "under": card, "limit": 10}))?;
    if let Some(tab) = find_summary_tab(&tabs) {
        press(tab)?;
        pause();
    }
    let scroll = wait_for(
        INDIVIDUAL_TOOL,
        "the individual training table binding its rows",
        || {
            for dd in shown(json!({"type": "SIDropdown", "under": card, "limit": 20}))? {
                if let Some(scroll) = scroll_of(&dd)? {
                    return Ok(Some(scroll));
                }
            }
            Ok(None)
        },
    )?;
    Ok((card, scroll))
}

/// Read the 4 individual-training dropdown values on one row of `TeamIndividualTrainingTool`.
fn read_individual_row(row: &str) -> Result<Option<(String, Vec<(Element, String)>)>, ToolError> {
    let name = shown(json!({"name": "primary-text", "under": row, "limit": 4}))?
        .into_iter()
        .find_map(|el| plain(&el));
    let Some(name) = name else {
        return Ok(None);
    };
    let dropdowns = shown(json!({"type": "SIDropdown", "under": row, "limit": 6}))?;
    if dropdowns.len() < 4 {
        return Ok(None);
    }
    let dd_labels = labels(&dropdowns)?;
    let pairs: Vec<(Element, String)> = dropdowns
        .into_iter()
        .zip(dd_labels)
        .map(|(el, l)| (el, l.map(|t| strip_markup(&t)).unwrap_or_default()))
        .collect();
    Ok(Some((name, pairs)))
}

/// The `game_individual_training_read` tool: open `TeamIndividualTrainingTool` (Resumo tab) and
/// read every player's in-possession role, out-of-possession role, additional focus and intensity.
pub fn individual_training_read(_arguments: &Value) -> ToolResult {
    let (_card, scroll) = open_individual_summary()?;
    let mut seen: Vec<String> = Vec::new();
    let mut players: Vec<Value> = Vec::new();
    scan_list(&scroll, LIST_STEP, LIST_VIEWS, || {
        let name_els = shown(json!({"name": "primary-text", "under": scroll, "limit": 40}))?;
        for el in name_els {
            let Some(row) = row_of(&scroll, &el.path) else {
                continue;
            };
            let Some((name, pairs)) = read_individual_row(&row)? else {
                continue;
            };
            if seen.iter().any(|s| s == &name) {
                continue;
            }
            seen.push(name.clone());
            players.push(json!({
                "player": name,
                "in_possession_role": pairs[0].1,
                "out_of_possession_role": pairs[1].1,
                "additional_focus": pairs[2].1,
                "intensity": pairs[3].1,
            }));
        }
        Ok(None::<()>)
    })?;
    Ok(json!({
        "count": players.len(),
        "players": players,
    }))
}

fn individual_field_index(field: &str) -> Result<usize, ToolError> {
    match field {
        "in_possession_role" => Ok(0),
        "out_of_possession_role" => Ok(1),
        "additional_focus" => Ok(2),
        "intensity" => Ok(3),
        other => Err(ToolError::invalid(
            format!("unknown individual training field {other:?}"),
            "Pass field as in_possession_role, out_of_possession_role, additional_focus or intensity.",
        )),
    }
}

/// The `game_individual_training_set` tool: find `player` in `TeamIndividualTrainingTool` (Resumo
/// tab), change one of his four dropdowns (`in_possession_role`, `out_of_possession_role`,
/// `additional_focus`, `intensity`) to `value`, and confirm by reading the row back.
pub fn individual_training_set(arguments: &Value) -> ToolResult {
    let player_arg = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player must be a non-empty player name",
                "Pass player as the name returned by game_individual_training_read.",
            )
        })?;
    let field = arguments
        .get("field")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("additional_focus");
    let field_idx = individual_field_index(field)?;
    let value_arg = arguments
        .get("value")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "value must be a non-empty option label",
                "Pass value as the dropdown option label (for example \"Resistência\", \"Finalização\", \"Intensidade Normal\", \"Dupla Intensidade\").",
            )
        })?;

    let (_card, scroll) = open_individual_summary()?;
    let found_row = scan_list(&scroll, LIST_STEP, LIST_VIEWS, || {
        for el in shown(json!({"name": "primary-text", "under": scroll, "limit": 40}))? {
            let Some(name) = plain(&el) else {
                continue;
            };
            if !same_player(&name, player_arg) {
                continue;
            }
            if let Some(row) = row_of(&scroll, &el.path)
                && let Some((shown_name, pairs)) = read_individual_row(&row)?
            {
                return Ok(Some((row, shown_name, pairs)));
            }
        }
        Ok(None)
    })?;

    let Some((row, shown_name, pairs)) = found_row else {
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!("no row in TeamIndividualTrainingTool binds {player_arg:?}"),
            "Call game_individual_training_read to see every player's name.",
        ));
    };

    let (dropdown, before) = pairs[field_idx].clone();
    if before.eq_ignore_ascii_case(value_arg) {
        return Ok(json!({
            "confirmed": true,
            "changed": false,
            "player": shown_name,
            "field": field,
            "before": before,
            "after": before,
        }));
    }
    if !dropdown.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the {field} dropdown for {shown_name} is disabled"),
            "Check if the assistant manager controls individual training.",
        ));
    }

    press(&dropdown)?;
    let options = wait_for(INDIVIDUAL_TOOL, "the dropdown options opening", || {
        let rows = shown(json!({"type": "DropdownRow", "limit": 40}))?;
        Ok((!rows.is_empty()).then_some(rows))
    })?;
    let option_labels = labels(&options)?;
    let needle = value_arg.to_lowercase();
    let matched = options
        .iter()
        .zip(&option_labels)
        .find(|(_, label)| {
            label.as_deref().is_some_and(|t| {
                let clean = strip_markup(t).to_lowercase();
                clean == needle || clean.contains(&needle)
            })
        })
        .map(|(el, _)| el);

    let Some(option_el) = matched else {
        let keep = options
            .iter()
            .zip(&option_labels)
            .find(|(_, label)| {
                label
                    .as_deref()
                    .is_some_and(|t| strip_markup(t).eq_ignore_ascii_case(&before))
            })
            .map(|(el, _)| el)
            .or_else(|| options.iter().find(|o| o.enabled));
        if let Some(fallback) = keep {
            let _ = press(fallback);
        }
        let offered: Vec<String> = option_labels
            .into_iter()
            .flatten()
            .map(|t| strip_markup(&t))
            .collect();
        return Err(ToolError::invalid(
            format!("{value_arg:?} is not an option for {field} on {shown_name}"),
            "Pass one of the listed options.",
        )
        .with_details(json!({ "options": offered })));
    };

    press(option_el)?;
    let (_, after) = read_until(
        READ_BACK_TRIES,
        || {
            Ok(read_individual_row(&row)?
                .map(|(_, p)| p[field_idx].1.clone())
                .unwrap_or_default())
        },
        |after: &String| after.to_lowercase().contains(&needle),
    )?;
    if !after.to_lowercase().contains(&needle) && after == before {
        return Err(not_confirmed(
            INDIVIDUAL_TOOL,
            format!(
                "pressed {value_arg:?} for {shown_name}.{field} but the row still reads {after:?}"
            ),
        ));
    }

    Ok(json!({
        "confirmed": true,
        "changed": after != before,
        "player": shown_name,
        "field": field,
        "before": before,
        "after": after,
    }))
}

const SESSION_SELECT_CARD: &str = "TrainingSessionSelectCard";
const TRAINING_CALENDAR: &str = "TrainingOverviewCalendar";
const SESSION_ITEM_ANCHOR: &str = "Training_TrainingSessionDynamicItem";
const CATEGORY_DROPDOWN: &str = "TrainingCategoryDropdown";
const RADIO_GROUP: &str = "unity-radio-button-group__container";
const MENU: &str = "FloatingElement";

fn read_card_session_names(card_path: &str) -> Result<Vec<(String, Element)>, ToolError> {
    let btns = find(json!({ "type": "SIButton", "under": card_path, "limit": 40 }))?;
    let mut out = Vec::new();
    for btn in btns {
        if !btn.shown || !btn.enabled || !btn.under(SESSION_ITEM_ANCHOR) {
            continue;
        }
        let name = shown(json!({ "name": "Name", "under": btn.path, "limit": 3 }))?
            .into_iter()
            .filter_map(|t| plain(&t))
            .next()
            .unwrap_or_default();
        out.push((name, btn));
    }
    Ok(out)
}

/// Open `TrainingSessionSelectCard` from `TrainingScreen` -> `TrainingOverviewCalendar` unless it
/// is open already, and return its path.
fn open_session_card() -> Result<String, ToolError> {
    if !panel_open(SESSION_SELECT_CARD)? {
        if !panel_open(TRAINING_SCREEN)? {
            bridge::open_tab(Some(TRAINING_SCREEN))?;
            wait_for_panel(SESSION_SELECT_CARD, TRAINING_SCREEN)?;
            pause();
        }
        let cal = wait_for(
            SESSION_SELECT_CARD,
            "TrainingOverviewCalendar showing",
            || {
                Ok(find(json!({ "name": TRAINING_CALENDAR, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown))
            },
        )?;
        let editable_btn = find(json!({ "type": "SIButton", "under": cal.path, "limit": 200 }))?
            .into_iter()
            .find(|el| el.shown && el.enabled && el.under(SESSION_ITEM_ANCHOR))
            .ok_or_else(|| {
                not_confirmed(
                    TRAINING_CALENDAR,
                    "no editable future training session slot found in TrainingOverviewCalendar",
                )
            })?;
        press(&editable_btn)?;
        wait_for_panel(SESSION_SELECT_CARD, SESSION_SELECT_CARD)?;
        pause();
    }

    let card = find(json!({ "name": SESSION_SELECT_CARD, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(SESSION_SELECT_CARD, "TrainingSessionSelectCard not found"))?;

    Ok(card)
}

/// Press `target_btn`, a session slot of `TrainingSessionSelectCard`, and pick the session
/// matching `session_q` (in `want_category` when given). Returns the session and category as the
/// card names them and whether the pick went through the card's Confirm, which closes the card.
fn pick_session(
    card: &str,
    target_btn: &Element,
    session_q: &str,
    want_category: Option<&str>,
) -> Result<(String, Option<String>, bool), ToolError> {
    press(target_btn)?;

    // The card lists its categories either in TrainingCategoryDropdown or, in a wider window,
    // as a row of tabs (live 2026-12-02 at 1896x1030). The session picker binds over a few frames
    // after the slot's press.
    let dd_inner = match poll_for(MENU_TRIES, || {
        Ok(
            find(json!({ "name": CATEGORY_DROPDOWN, "under": card, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown),
        )
    })? {
        Some(cat_dd) => Some(
            find(json!({ "type": "SIDropdown", "under": cat_dd.path, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown)
                .unwrap_or(cat_dd),
        ),
        None => None,
    };

    let session_lower = session_q.to_lowercase();
    // Both the session radios and the category tabs sit in a radio group; the sessions' group
    // is inside a scroll view, the tabs' is not.
    let radio_texts = |in_list: bool| -> Result<Vec<Element>, ToolError> {
        Ok(
            shown(json!({ "type": "SIText", "under": card, "limit": 150 }))?
                .into_iter()
                .filter(|t| {
                    t.ancestors.first().map(String::as_str) == Some(RADIO_GROUP)
                        && (t.ancestors.get(1).map(String::as_str)
                            == Some("unity-content-container"))
                            == in_list
                })
                .collect(),
        )
    };
    let find_radio = || -> Result<Option<(String, Element)>, ToolError> {
        Ok(radio_texts(true)?
            .into_iter()
            .filter_map(|t| plain(&t).map(|s| (s, t)))
            .find(|(s, _)| {
                let l = s.to_lowercase();
                l == session_lower || l.contains(&session_lower)
            }))
    };

    let mut matched_category: Option<String> = None;
    let mut matched_radio = if want_category.is_none() {
        find_radio()?
    } else {
        None
    };

    if matched_radio.is_none() {
        if let Some(dd_inner) = &dd_inner {
            press(dd_inner)?;
            let menu = wait_for(
                SESSION_SELECT_CARD,
                "TrainingCategoryDropdown opening",
                || {
                    Ok(find(json!({ "name": MENU, "limit": 3 }))?
                        .into_iter()
                        .find(|el| el.shown && el.children > 0))
                },
            )?;
            let cat_labels: Vec<String> =
                shown(json!({ "type": "SIText", "under": menu.path, "limit": 20 }))?
                    .into_iter()
                    .filter_map(|t| plain(&t))
                    .collect();
            // Close or immediately pick matching category.
            for cat in &cat_labels {
                if let Some(cf) = want_category {
                    if !cat.to_lowercase().contains(&cf.to_lowercase()) {
                        continue;
                    }
                }
                // Reopen dropdown if closed.
                let menu_now = match find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0)
                {
                    Some(m) => m,
                    None => {
                        press(dd_inner)?;
                        wait_for(
                            SESSION_SELECT_CARD,
                            "TrainingCategoryDropdown reopening",
                            || {
                                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                                    .into_iter()
                                    .find(|el| el.shown && el.children > 0))
                            },
                        )?
                    }
                };
                if let Some(cat_el) =
                    shown(json!({ "type": "SIText", "under": menu_now.path, "limit": 20 }))?
                        .into_iter()
                        .find(|t| plain(t).as_deref() == Some(cat.as_str()))
                {
                    press(&cat_el)?;
                    pause();
                    if let Some(hit) = find_radio()? {
                        matched_category = Some(cat.clone());
                        matched_radio = Some(hit);
                        break;
                    }
                }
            }
        } else {
            for tab in radio_texts(false)? {
                let Some(cat) = plain(&tab) else { continue };
                if let Some(cf) = want_category
                    && !cat.to_lowercase().contains(&cf.to_lowercase())
                {
                    continue;
                }
                press(&tab)?;
                if let Some(hit) = poll_for(MENU_TRIES, &find_radio)? {
                    matched_category = Some(cat);
                    matched_radio = Some(hit);
                    break;
                }
            }
        }
    }

    let Some((matched_session, radio_el)) = matched_radio else {
        return Err(ToolError::invalid(
            format!("no training session matching {session_q:?}"),
            "Try e.g. \"Recuperação\", \"Descanso\", \"Condição física\", \"Estilo de passe\".",
        ));
    };
    press(&radio_el)?;
    // The tabbed layout stages the pick behind Confirmar.
    let mut staged = false;
    if let Some(confirm) = shown(json!({ "type": "SIText", "under": card, "limit": 150 }))?
        .into_iter()
        .find(|t| t.ancestors.first().map(String::as_str) == Some("confirm") && t.enabled)
    {
        press(&confirm)?;
        staged = true;
    }
    Ok((matched_session, matched_category, staged))
}

const MONTH_DROPDOWN: &str = "MonthDropdown";

/// The day number a calendar header starts with: "1 Dec" and "27" read 1 and 27.
fn day_number(text: &str) -> Option<u32> {
    let digits: String = text
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn days_in_month(year: u32, month: u32) -> u32 {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The weekday of a date, Monday 0 to Sunday 6: the calendar's columns, which open on Monday
/// (live 2026-12-04: its first column showed Monday 26 November 2029).
fn weekday(year: u32, month: u32, day: u32) -> u32 {
    const OFFSETS: [u32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let sunday0 = (y + y / 4 - y / 100 + y / 400 + OFFSETS[month as usize - 1] + day) % 7;
    (sunday0 + 6) % 7
}

/// One day of the training calendar or of the session card's week: the number its header
/// shows, its column (0 is Monday) and its session slots by number (1 to 3). A slot holding a
/// match or another event has no session button and is absent.
#[derive(Clone, Debug, Default)]
struct CalendarDay {
    number: Option<u32>,
    column: usize,
    header: String,
    slots: Vec<(u32, Element)>,
}

/// Group session buttons under the day headers they belong to. `weeks` holds each week's
/// headers in order. A button belongs to the header it shares the most path segments with, and
/// its slot is the segment where a day's slots part, plus one.
fn calendar_days(weeks: &[Vec<Element>], buttons: &[Element]) -> Vec<CalendarDay> {
    let mut days: Vec<CalendarDay> = weeks
        .iter()
        .flat_map(|headers| {
            headers
                .iter()
                .enumerate()
                .map(|(column, header)| CalendarDay {
                    number: plain(header).as_deref().and_then(day_number),
                    column,
                    header: header.path.clone(),
                    slots: Vec::new(),
                })
        })
        .collect();
    let mut grouped: Vec<Vec<&Element>> = vec![Vec::new(); days.len()];
    for button in buttons {
        if let Some((index, _)) = days.iter().enumerate().max_by_key(|(index, day)| {
            (
                shared_segments(&day.header, &button.path),
                usize::MAX - index,
            )
        }) {
            grouped[index].push(button);
        }
    }
    let depth = grouped.iter().find_map(|group| {
        let first: Vec<&str> = group.first()?.path.split('/').collect();
        group
            .iter()
            .skip(1)
            .find_map(|other| other.path.split('/').zip(&first).position(|(a, b)| a != *b))
    });
    for (day, group) in days.iter_mut().zip(grouped) {
        for (order, button) in group.into_iter().enumerate() {
            let slot = depth
                .and_then(|depth| button.path.split('/').nth(depth))
                .and_then(|segment| segment.parse::<u32>().ok())
                .map_or(order as u32 + 1, |segment| segment + 1);
            day.slots.push((slot, button.clone()));
        }
    }
    days
}

/// The runs of consecutive day numbers in a calendar grid, as index ranges: a full month grid
/// reads the last days of the month before, the month, then the first days of the month after.
/// A grid may also lack its leading weeks: the calendar builds no week without session slots,
/// such as the days before a career starts (live 2026-12-09, Portuguese client: July 2026 read
/// from its 13th on).
fn day_runs(days: &[CalendarDay]) -> Vec<std::ops::Range<usize>> {
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    for (index, day) in days.iter().enumerate() {
        let Some(number) = day.number else {
            continue;
        };
        match runs.last_mut() {
            Some(run)
                if run.end == index && days[index - 1].number.is_some_and(|n| n + 1 == number) =>
            {
                run.end = index + 1;
            }
            _ => runs.push(index..index + 1),
        }
    }
    runs
}

/// Whether run `at` of the grid is `month` of `year`: its days fall in their weekday columns, it
/// opens on the 1st unless the grid starts with it, it closes on the month's last day unless the
/// grid ends with it, the run before it closes the month before, and the run after opens on a 1st.
fn run_is_month(
    days: &[CalendarDay],
    runs: &[std::ops::Range<usize>],
    at: usize,
    (year, month): (u32, u32),
) -> bool {
    let run = &runs[at];
    let (Some(first), Some(last)) = (days[run.start].number, days[run.end - 1].number) else {
        return false;
    };
    let length = days_in_month(year, month);
    let (before_year, before_month) = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    first >= 1
        && last <= length
        && (run.start == 0 || first == 1)
        && (run.end == days.len() || last == length)
        && days[run.clone()].iter().all(|day| {
            day.number
                .is_some_and(|n| weekday(year, month, n) as usize == day.column)
        })
        && (at == 0
            || days[runs[at - 1].end - 1].number == Some(days_in_month(before_year, before_month)))
        && runs
            .get(at + 1)
            .is_none_or(|next| days[next.start].number == Some(1))
}

/// The range of the grid's cells that are `month` of `year`: the longest run of days that fits it.
fn month_run(days: &[CalendarDay], date: (u32, u32)) -> Option<std::ops::Range<usize>> {
    let runs = day_runs(days);
    (0..runs.len())
        .filter(|&at| run_is_month(days, &runs, at, date))
        .max_by_key(|&at| (runs[at].len(), usize::MAX - at))
        .map(|at| runs[at].clone())
}

/// The months of `year` a calendar grid can show: the month its longest run of days fits, told
/// by the weekday of each day, the month's length and the runs on either side.
fn month_candidates(days: &[CalendarDay], year: u32) -> Vec<u32> {
    let runs = day_runs(days);
    let Some(longest) = runs.iter().map(|run| run.len()).max() else {
        return Vec::new();
    };
    (1..=12)
        .filter(|&month| {
            (0..runs.len())
                .any(|at| runs[at].len() == longest && run_is_month(days, &runs, at, (year, month)))
        })
        .collect()
}

/// The month of `year` a calendar grid shows, when its days tell it apart from every other.
fn month_shown(days: &[CalendarDay], year: u32) -> Option<u32> {
    match month_candidates(days, year)[..] {
        [month] => Some(month),
        _ => None,
    }
}

/// Day `day` of `month` of `year` on a grid that shows that month.
fn month_day(days: &[CalendarDay], (year, month): (u32, u32), day: u32) -> Option<&CalendarDay> {
    let run = month_run(days, (year, month))?;
    days[run].iter().find(|cell| cell.number == Some(day))
}

/// The four-digit year in the calendar's month label ("December 2029").
fn label_year(label: &str) -> Option<u32> {
    label
        .split(|c: char| !c.is_ascii_digit())
        .find(|part| part.len() == 4)
        .and_then(|part| part.parse().ok())
}

/// The month a calendar label names, in the languages the game ships with: "December 2029",
/// "Julho de 2026", "Juli 2026", "julio de 2026". Full names and three-letter abbreviations.
fn label_month(label: &str) -> Option<u32> {
    const MONTHS: [&[&str]; 12] = [
        &[
            "january", "janeiro", "enero", "janvier", "januar", "gennaio", "januari",
        ],
        &[
            "february",
            "fevereiro",
            "febrero",
            "fevrier",
            "februar",
            "febbraio",
            "februari",
        ],
        &["march", "marco", "marzo", "mars", "marz", "maart"],
        &["april", "abril", "avril", "aprile"],
        &["may", "maio", "mayo", "mai", "maggio", "mei"],
        &["june", "junho", "junio", "juin", "juni", "giugno"],
        &["july", "julho", "julio", "juillet", "juli", "luglio"],
        &["august", "agosto", "aout", "augustus"],
        &[
            "september",
            "setembro",
            "septiembre",
            "septembre",
            "settembre",
        ],
        &[
            "october", "outubro", "octubre", "octobre", "oktober", "ottobre",
        ],
        &["november", "novembro", "noviembre", "novembre"],
        &[
            "december",
            "dezembro",
            "diciembre",
            "decembre",
            "dezember",
            "dicembre",
        ],
    ];
    let folded: String = label
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            other => other.to_ascii_lowercase(),
        })
        .collect();
    let mut found = None;
    for word in folded.split(|c: char| !c.is_ascii_alphabetic()) {
        if word.len() < 3 {
            continue;
        }
        let hit = MONTHS.iter().position(|names| {
            names
                .iter()
                .any(|name| *name == word || (word.len() == 3 && name.starts_with(word)))
        });
        if let Some(index) = hit {
            if found.is_some_and(|seen| seen != index) {
                return None;
            }
            found = Some(index);
        }
    }
    found.map(|index| index as u32 + 1)
}

/// The month a calendar shows: named by its label when the label reads as a month, and then
/// only when the grid's days fit it (a grid that does not is stale or mid-redraw: `None`, never
/// the twin month the days alone would pick). Told apart by the days alone only when the label
/// names no month.
fn calendar_month(label: Option<&str>, days: &[CalendarDay]) -> Option<(u32, u32)> {
    let year = label.and_then(label_year)?;
    match label.and_then(label_month) {
        Some(named) => month_run(days, (year, named)).map(|_| (year, named)),
        None => month_shown(days, year).map(|month| (year, month)),
    }
}

/// Whether a calendar showing `label` and `days` is on `month` of `year`. A label that names a
/// month must name this one; only a label without a month name leaves it to the months its days
/// fit (a month opening on a Monday leaves no day before it to tell a twin apart). Either way
/// the grid must place the month's days.
fn calendar_shows(label: Option<&str>, days: &[CalendarDay], (year, month): (u32, u32)) -> bool {
    label.and_then(label_year) == Some(year)
        && match label.and_then(label_month) {
            Some(named) => named == month,
            None => month_candidates(days, year).contains(&month),
        }
        && month_run(days, (year, month)).is_some()
}

fn header_texts(under: &str) -> Result<Vec<Element>, ToolError> {
    Ok(
        shown(json!({ "type": "SIText", "under": under, "limit": 200 }))?
            .into_iter()
            .filter(|el| el.ancestors.first().map(String::as_str) == Some("Header"))
            .collect(),
    )
}

fn session_buttons(under: &str, limit: u32) -> Result<Vec<Element>, ToolError> {
    Ok(
        find(json!({ "type": "SIButton", "under": under, "limit": limit }))?
            .into_iter()
            .filter(|el| el.shown && el.under(SESSION_ITEM_ANCHOR))
            .collect(),
    )
}

/// The calendar's month label and its days. The calendar holds more texts than one read
/// returns, so each week's headers are read under that week.
fn read_calendar(cal: &str) -> Result<(Option<String>, Vec<CalendarDay>), ToolError> {
    let label = match find(json!({ "name": MONTH_DROPDOWN, "under": cal, "limit": 3 }))?
        .into_iter()
        .next()
    {
        Some(dropdown) => shown(json!({ "type": "SIText", "under": dropdown.path, "limit": 5 }))?
            .iter()
            .find_map(plain),
        None => None,
    };
    let buttons = session_buttons(cal, 200)?;
    let Some(first) = buttons.first() else {
        return Ok((label, Vec::new()));
    };
    let common = buttons
        .iter()
        .map(|button| shared_segments(&first.path, &button.path))
        .min()
        .unwrap_or(0);
    let segments: Vec<&str> = first.path.split('/').collect();
    let base = segments[..common.min(segments.len())].join("/");
    let mut weeks: Vec<String> = Vec::new();
    for button in &buttons {
        let week = button
            .path
            .split('/')
            .take(common + 1)
            .collect::<Vec<_>>()
            .join("/");
        if !weeks.contains(&week) {
            weeks.push(week);
        }
    }
    if weeks.len() < 2 {
        // One week's slots only: the week segment is unknown, read the grid at once.
        return Ok((label, calendar_days(&[header_texts(&base)?], &buttons)));
    }
    let mut headers = Vec::new();
    for week in &weeks {
        headers.push(header_texts(week)?);
    }
    let days = calendar_days(&headers, &buttons);
    if !days.len().is_multiple_of(7) {
        return Err(not_confirmed(
            TRAINING_CALENDAR,
            format!(
                "the training calendar read {} days, not whole weeks",
                days.len()
            ),
        ));
    }
    Ok((label, days))
}

fn calendar_path() -> Result<String, ToolError> {
    if !panel_open(TRAINING_SCREEN)? {
        bridge::open_tab(Some(TRAINING_SCREEN))?;
        wait_for_panel(TRAINING_CALENDAR, TRAINING_SCREEN)?;
        pause();
    }
    Ok(wait_for(
        TRAINING_CALENDAR,
        "TrainingOverviewCalendar showing",
        || {
            Ok(find(json!({ "name": TRAINING_CALENDAR, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown))
        },
    )?
    .path)
}

/// Press the calendar's button under `anchor` ("Prev", "Next", "Today") and wait for the month
/// label to change. False when the button is absent or disabled.
fn calendar_step(cal: &str, anchor: &str) -> Result<bool, ToolError> {
    let Some(button) = find(json!({ "type": "SIButton", "under": cal, "limit": 200 }))?
        .into_iter()
        .find(|el| el.shown && el.enabled && el.under(anchor) && !el.under(SESSION_ITEM_ANCHOR))
    else {
        return Ok(false);
    };
    let (before, _) = read_calendar(cal)?;
    press(&button)?;
    let (changed, _) = read_until(
        MENU_TRIES,
        || Ok(read_calendar(cal)?.0),
        |label: &Option<String>| *label != before,
    )?;
    if changed {
        // The label moves before the grid rebinds: wait for its days to settle too.
        settled(READ_BACK_TRIES, || {
            Ok(read_calendar(cal)?
                .1
                .iter()
                .map(|day| day.number)
                .collect::<Vec<_>>())
        })?;
    }
    Ok(changed)
}

/// Show the month of `date` on the calendar and return its days. The month shown is told apart
/// by its days, not by the month's name, which is in the client's language.
fn show_month(cal: &str, (year, month): (u32, u32)) -> Result<Vec<CalendarDay>, ToolError> {
    calendar_step(cal, "Today")?;
    let step = "the training calendar's month";
    let target = (year * 12 + month) as i64;
    for _ in 0..3 {
        let (label, days) = read_calendar(cal)?;
        let shown = calendar_month(label.as_deref(), &days);
        let Some((shown_year, shown_month)) = shown else {
            // A rare month whose days match another one of the year: look one month on.
            if !calendar_step(cal, "Next")? {
                break;
            }
            continue;
        };
        let delta = target - (shown_year * 12 + shown_month) as i64;
        if delta == 0 {
            return Ok(days);
        }
        let anchor = if delta > 0 { "Next" } else { "Prev" };
        for _ in 0..delta.unsigned_abs() {
            if !calendar_step(cal, anchor)? {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    format!("the training calendar does not go to {year:04}-{month:02}"),
                    "Its Prev or Next button is disabled there; pass a date the calendar reaches.",
                ));
            }
        }
        break;
    }
    // Counted steps from a month told apart: the label must name the target, or, naming no
    // month, the target must be among the months its days fit.
    let (label, days) = read_calendar(cal)?;
    if calendar_shows(label.as_deref(), &days, (year, month)) {
        return Ok(days);
    }
    Err(not_confirmed(
        step,
        format!("the calendar does not show {year:04}-{month:02}; its label reads {label:?}"),
    ))
}

fn slot_name(button: &Element) -> Result<String, ToolError> {
    Ok(
        shown(json!({ "name": "Name", "under": button.path, "limit": 3 }))?
            .iter()
            .find_map(plain)
            .unwrap_or_default(),
    )
}

fn close_session_card() -> Result<(), ToolError> {
    if !panel_open(SESSION_SELECT_CARD)? {
        return Ok(());
    }
    let card = find(json!({ "name": SESSION_SELECT_CARD, "limit": 3 }))?
        .into_iter()
        .next();
    if let Some(close) = match card {
        Some(card) => find(json!({ "type": "SIButton", "under": card.path, "limit": 10 }))?
            .into_iter()
            .find(|b| b.shown && b.under("close-button")),
        None => None,
    } {
        press(&close)?;
    }
    if !panel_closes(SESSION_SELECT_CARD, MODAL_TRIES)? {
        return Err(not_confirmed(
            SESSION_SELECT_CARD,
            "TrainingSessionSelectCard did not close",
        ));
    }
    Ok(())
}

/// How to answer the game's question when general training is delegated: take control for this
/// change only, or of all general training.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TakeControl {
    Once,
    All,
}

impl TakeControl {
    fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "once" => Some(Self::Once),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::All => "all",
        }
    }

    /// The question's button: "Yes, but only this once" is its primary button and "Yes, and take
    /// control of all general training" its secondary one (live 2026-12-04, English client).
    fn frame(self) -> &'static str {
        match self {
            Self::Once => "si-visible-primary",
            Self::All => "si-visible-secondary",
        }
    }
}

/// The question the game asks at the card's Confirm when the assistant runs general training:
/// "Do you want to take control of general training?", with "only this once", "all general
/// training" and Cancel. Answered by `take_control`, or cancelled and refused without it.
fn answer_take_control(take_control: Option<TakeControl>) -> Result<Value, ToolError> {
    let modal = find(json!({ "name": MODAL_DIALOG, "limit": 3 }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(MODAL_DIALOG, "the take-control question did not open"))?;
    let texts = shown(json!({ "type": "SIText", "under": modal.path, "limit": 30 }))?;
    let text = |name: &str| {
        texts
            .iter()
            .find(|t| t.name.as_deref() == Some(name))
            .and_then(plain)
    };
    let question = json!({
        "title": text("dialog-title"),
        "message": text("dialog-description"),
        "choices": texts
            .iter()
            .filter(|t| t.under("notifications-modal-dialog-actions-default"))
            .filter_map(plain)
            .collect::<Vec<_>>(),
    });
    let frame = take_control.map_or("si-visible-tertiary", TakeControl::frame);
    let button = find(json!({ "type": "SIButton", "under": modal.path, "limit": 10 }))?
        .into_iter()
        .find(|b| b.shown && b.enabled && b.under(frame))
        .ok_or_else(|| {
            not_confirmed(
                MODAL_DIALOG,
                format!("the take-control question has no {frame} button"),
            )
            .with_details(json!({ "question": question }))
        })?;
    // A press while the question still binds is lost (live: Cancel pressed at once left it
    // open); press again only while it stays open.
    let mut closed = false;
    for _ in 0..3 {
        pause();
        press(&button)?;
        if panel_closes(MODAL_DIALOG, MODAL_TRIES)? {
            closed = true;
            break;
        }
    }
    if !closed {
        return Err(
            not_confirmed(MODAL_DIALOG, "the take-control question did not close")
                .with_details(json!({ "question": question })),
        );
    }
    if take_control.is_none() {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "general training is delegated: the game asks to take control of it first",
            "The question was cancelled and nothing changed. Pass take_control \"once\" to take \
             control for this change only, or \"all\" to take control of all general training.",
        )
        .with_details(json!({ "question": question })));
    }
    Ok(question)
}

/// With the assistant running general training, the card's Confirm closes the card and asks to
/// take control (live 2026-12-04: the card opened at once, the question about 3 s later, after
/// the pick). Answer it as `take_control` says, or cancel it and refuse. `None` when nothing asked.
fn take_control_if_asked(
    take_control: Option<TakeControl>,
) -> Result<Option<&'static str>, ToolError> {
    if !panel_opens(MODAL_DIALOG, MODAL_TRIES)? {
        return Ok(None);
    }
    answer_take_control(take_control)?;
    Ok(take_control.map(TakeControl::key))
}

/// `game_training_schedule_set` with `date`: read, or set, session `slot` (1 to 3) of that day.
fn schedule_by_date(
    date: (u32, u32, u32),
    slot: u32,
    session: Option<&str>,
    category: Option<&str>,
    take_control: Option<TakeControl>,
) -> ToolResult {
    let (year, month, day) = date;
    let date_text = format!("{year:04}-{month:02}-{day:02}");
    close_session_card()?;
    let cal = calendar_path()?;
    let days = show_month(&cal, (year, month))?;
    let cell = month_day(&days, (year, month), day)
        .cloned()
        .ok_or_else(|| {
            not_confirmed(
                TRAINING_CALENDAR,
                format!("{date_text} is not on the calendar"),
            )
        })?;
    let Some((_, button)) = cell
        .slots
        .iter()
        .find(|(number, _)| *number == slot)
        .cloned()
    else {
        let mut names = Vec::new();
        for (number, button) in &cell.slots {
            names.push(json!({ "slot": number, "session": slot_name(button)? }));
        }
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{date_text} has no training session in slot {slot}"),
            "A match or another event takes that slot; pass a slot the day lists.",
        )
        .with_details(json!({ "slots": names })));
    };
    let before = slot_name(&button)?;
    let Some(session_q) = session else {
        return Ok(json!({
            "date": date_text,
            "slot": slot,
            "session": before,
            "editable": button.enabled,
            "confirmed": false,
        }));
    };
    if !button.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("slot {slot} of {date_text} cannot be changed"),
            "The calendar disables days already past; pass a later date.",
        )
        .with_details(json!({ "session": before })));
    }
    press(&button)?;
    // A closed card stays in the tree: check it is open before reading it.
    if !panel_opens(SESSION_SELECT_CARD, MODAL_TRIES)? {
        return Err(not_confirmed(
            SESSION_SELECT_CARD,
            "TrainingSessionSelectCard did not open after the slot's press",
        ));
    }
    let card = wait_for(
        SESSION_SELECT_CARD,
        "TrainingSessionSelectCard showing",
        || {
            Ok(find(json!({ "name": SESSION_SELECT_CARD, "limit": 3 }))?
                .into_iter()
                .next())
        },
    )?
    .path;
    // The card shows the pressed day's week; find the day by its number in that week.
    let week = settled(READ_BACK_TRIES, || {
        Ok(
            calendar_days(&[header_texts(&card)?], &session_buttons(&card, 60)?)
                .into_iter()
                .filter(|cell| cell.number == Some(day))
                .flat_map(|cell| cell.slots)
                .filter(|(number, _)| *number == slot)
                .map(|(_, button)| button)
                .collect::<Vec<_>>(),
        )
    })?;
    let Some(target) = week.into_iter().next() else {
        close_session_card()?;
        return Err(not_confirmed(
            SESSION_SELECT_CARD,
            format!("the session card does not show slot {slot} of day {day}"),
        ));
    };
    let (matched_session, matched_category, staged) =
        pick_session(&card, &target, session_q, category)?;
    let took_control = take_control_if_asked(take_control)?;
    // Confirm closes the card; close it when the pick left it open.
    if !(staged && panel_closes(SESSION_SELECT_CARD, MODAL_TRIES)?) {
        close_session_card()?;
    }

    let wanted = matched_session.to_lowercase();
    let (confirmed, after) = read_until(
        READ_BACK_TRIES,
        || {
            let (_, days) = read_calendar(&cal)?;
            let found = month_day(&days, (year, month), day)
                .and_then(|cell| cell.slots.iter().find(|(number, _)| *number == slot))
                .map(|(_, button)| button.clone());
            match found {
                Some(button) => slot_name(&button),
                None => Ok(String::new()),
            }
        },
        |after: &String| {
            let after = after.to_lowercase();
            !after.is_empty() && (after.contains(&wanted) || wanted.contains(&after))
        },
    )?;
    if !confirmed {
        return Err(not_confirmed(
            TRAINING_CALENDAR,
            format!("slot {slot} of {date_text} reads {after:?}, not {matched_session:?}"),
        )
        .with_details(json!({ "before": before })));
    }
    Ok(json!({
        "date": date_text,
        "slot": slot,
        "confirmed": true,
        "category": matched_category,
        "session": matched_session,
        "before": before,
        "after": after,
        "changed": after != before,
        "took_control": took_control,
    }))
}

/// The `game_training_schedule_set` tool: open an editable future week in
/// `TrainingSessionSelectCard` (from `TrainingScreen` -> `TrainingOverviewCalendar`), read its
/// editable session slots and categories (when `session` is omitted), or assign `session` (and
/// optional `category`) to a slot (`slot_index`, 0-based among editable slots in the week, default
/// 0) and confirm by reading the slot back.
pub fn training_schedule_set(arguments: &Value) -> ToolResult {
    let date = match arguments.get("date").and_then(Value::as_str).map(str::trim) {
        Some(text) if !text.is_empty() => {
            Some(super::profile::parse_date(text).ok_or_else(|| {
                ToolError::invalid(
                    format!("date {text:?} is not a calendar date"),
                    "Pass date as YYYY-MM-DD, e.g. 2029-12-10.",
                )
            })?)
        }
        _ => None,
    };
    let slot = arguments.get("slot").and_then(Value::as_u64);
    if let Some(slot) = slot
        && !(1..=3).contains(&slot)
    {
        return Err(ToolError::invalid(
            format!("slot {slot} is not a session slot"),
            "Pass slot 1, 2 or 3: the day's first, second or third session.",
        ));
    }
    if slot.is_some() && date.is_none() {
        return Err(ToolError::invalid(
            "slot needs a date",
            "Pass date (YYYY-MM-DD) with slot, or slot_index without a date.",
        ));
    }
    let take_control = match arguments.get("take_control").and_then(Value::as_str) {
        Some(text) => Some(TakeControl::parse(text).ok_or_else(|| {
            ToolError::invalid(
                format!("take_control {text:?} is not once or all"),
                "Pass take_control \"once\" or \"all\".",
            )
        })?),
        None => None,
    };
    if date.is_some() && arguments.get("slot_index").is_some() {
        return Err(ToolError::invalid(
            "slot_index and date do not go together",
            "With date, pick the day's session with slot (1 to 3).",
        ));
    }
    let want_session = arguments
        .get("session")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_category = arguments
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(date) = date {
        return schedule_by_date(
            date,
            slot.unwrap_or(1) as u32,
            want_session,
            want_category,
            take_control,
        );
    }
    let slot_index = arguments
        .get("slot_index")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;

    let card = open_session_card()?;

    // The card binds in stages; a slot path read before it settles no longer resolves.
    let slots = settled(READ_BACK_TRIES, || read_card_session_names(&card))?;
    if slots.is_empty() {
        let _ = close_session_card();
        return Err(not_confirmed(
            SESSION_SELECT_CARD,
            "no editable session slots found in TrainingSessionSelectCard",
        ));
    }

    let Some(session_q) = want_session else {
        let slots_out: Vec<Value> = slots
            .iter()
            .enumerate()
            .map(|(i, (name, _))| json!({ "slot_index": i, "session": name }))
            .collect();
        // Also read currently visible category options.
        let visible_options: Vec<String> =
            shown(json!({ "type": "SIText", "under": card, "limit": 120 }))?
                .into_iter()
                .filter(|t| t.under("unity-radio-button-group__container"))
                .filter_map(|t| plain(&t))
                .collect();
        close_session_card()?;
        return Ok(json!({
            "confirmed": false,
            "editable_slots_count": slots_out.len(),
            "slots": slots_out,
            "visible_sessions": visible_options,
            "note": "Pass `session` (and optionally `category` and `slot_index`) to change a training session.",
        }));
    };

    if slot_index >= slots.len() {
        let _ = close_session_card();
        return Err(ToolError::invalid(
            format!("slot_index {slot_index} out of range (0..{})", slots.len()),
            "Call game_training_schedule_set with no arguments to see editable slots.",
        ));
    }
    let (before_name, target_btn) = slots[slot_index].clone();
    let (matched_session, matched_category, staged) =
        match pick_session(&card, &target_btn, session_q, want_category) {
            Ok(picked) => picked,
            Err(error) => {
                let _ = close_session_card();
                return Err(error);
            }
        };
    let took_control = take_control_if_asked(take_control)?;
    // Confirmar closes the card; read the slot back from the card opened afresh.
    let card = if staged && panel_closes(SESSION_SELECT_CARD, MODAL_TRIES)? {
        open_session_card()?
    } else {
        card
    };

    let wanted = matched_session.to_lowercase();
    let (confirmed, after_name) = read_until(
        READ_BACK_TRIES,
        || {
            Ok(read_card_session_names(&card)?
                .get(slot_index)
                .map(|(n, _)| n.clone())
                .unwrap_or_default())
        },
        |after: &String| {
            let after = after.to_lowercase();
            !after.is_empty() && (after.contains(&wanted) || wanted.contains(&after))
        },
    )?;

    // Close TrainingSessionSelectCard cleanly.
    close_session_card()?;

    Ok(json!({
        "confirmed": confirmed,
        "slot_index": slot_index,
        "category": matched_category,
        "session": matched_session,
        "before": before_name,
        "after": after_name,
        "changed": after_name != before_name,
        "took_control": took_control,
    }))
}

#[allow(dead_code)] // Wired into tools/mod.rs in the follow-up integration commit.
mod schedule_manage {
    use super::*;

    const UI_BINDINGS_BATCH: usize = 64;

    /// Actions supported by `game_training_schedule_manage`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum ScheduleAction {
        Read,
        SelectSchedule,
        CopyWeek,
        PasteWeek,
        ResetWeek,
        ClearWeek,
        CreateCustom,
        DeleteCustom,
    }

    impl ScheduleAction {
        pub(super) fn parse(text: &str) -> Option<Self> {
            match text.trim().to_ascii_lowercase().as_str() {
                "read" => Some(Self::Read),
                "select_schedule" => Some(Self::SelectSchedule),
                "copy_week" => Some(Self::CopyWeek),
                "paste_week" => Some(Self::PasteWeek),
                "reset_week" => Some(Self::ResetWeek),
                "clear_week" => Some(Self::ClearWeek),
                "create_custom" => Some(Self::CreateCustom),
                "delete_custom" => Some(Self::DeleteCustom),
                _ => None,
            }
        }

        pub(super) fn as_str(self) -> &'static str {
            match self {
                Self::Read => "read",
                Self::SelectSchedule => "select_schedule",
                Self::CopyWeek => "copy_week",
                Self::PasteWeek => "paste_week",
                Self::ResetWeek => "reset_week",
                Self::ClearWeek => "clear_week",
                Self::CreateCustom => "create_custom",
                Self::DeleteCustom => "delete_custom",
            }
        }
    }

    /// A weekly training schedule control discovered via `ui_bindings` `InteropEventIDs`.
    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct ScheduleControl {
        pub(super) action: &'static str,
        pub(super) event: String,
        pub(super) element: Element,
    }

    /// Map a verified FM 27 training schedule `InteropEventID` to its logical action key.
    pub(super) fn match_schedule_event_action(event_name: &str) -> Option<&'static str> {
        let trimmed = event_name.trim();
        if trimmed.eq_ignore_ascii_case("EventFmxCopyTrainingWeek") {
            Some("copy_week")
        } else if trimmed.eq_ignore_ascii_case("EventFmxPasteTrainingWeek") {
            Some("paste_week")
        } else if trimmed.eq_ignore_ascii_case("EventFmxResetTrainingWeek") {
            Some("reset_week")
        } else if trimmed.eq_ignore_ascii_case("EventFmxClearTrainingSchedule") {
            Some("clear_week")
        } else if trimmed.eq_ignore_ascii_case("EventFmxCreateCustomTrainingSchedule")
            || trimmed.eq_ignore_ascii_case("EventFmxBeginCustomTrainingSchedule")
        {
            Some("create_custom")
        } else if trimmed.eq_ignore_ascii_case("EventFmxSaveCustomTrainingSchedule")
            || trimmed.eq_ignore_ascii_case("EventFmxConfirmTrainingSchedule")
        {
            Some("save_custom")
        } else if trimmed.eq_ignore_ascii_case("EventFmxDeleteCustomTrainingSchedule")
            || trimmed.eq_ignore_ascii_case("EventFmxRequestDeleteCustomTrainingSchedule")
        {
            Some("delete_custom")
        } else {
            None
        }
    }

    /// Collect event names / types carried by one item of a `ui_bindings` response.
    fn binding_item_event_names(item: &Value) -> Vec<String> {
        let mut out = Vec::new();
        let mut push_unique = |s: &str| {
            let trimmed = s.trim();
            if !trimmed.is_empty() && !out.iter().any(|existing: &String| existing == trimmed) {
                out.push(trimmed.to_owned());
            }
        };
        if let Some(events) = item.get("events").and_then(Value::as_array) {
            for ev in events {
                for key in ["event_name", "event", "type", "action", "action_id"] {
                    if let Some(s) = ev.get(key).and_then(Value::as_str) {
                        push_unique(s);
                    }
                }
                if let Some(bound) = ev.get("bound").and_then(Value::as_object) {
                    for val in bound.values() {
                        if let Some(s) = val.as_str()
                            && s.starts_with("EventFmx")
                        {
                            push_unique(s);
                        }
                    }
                }
            }
        }
        if let Some(bindings) = item.get("bindings").and_then(Value::as_array) {
            for entry in bindings {
                if let Some(values) = entry.get("values").and_then(Value::as_object) {
                    for val in values.values() {
                        if let Some(s) = val.as_str()
                            && s.starts_with("EventFmx")
                        {
                            push_unique(s);
                        }
                    }
                }
            }
        }
        out
    }

    /// Match `buttons` against `ui_bindings` `items` to discover weekly training schedule controls.
    pub(super) fn discover_schedule_actions(
        buttons: &[Element],
        items: &[Value],
    ) -> Vec<ScheduleControl> {
        let mut controls = Vec::new();
        for item in items {
            let Some(path) = item.get("path").and_then(Value::as_str) else {
                continue;
            };
            let Some(element) = buttons.iter().find(|b| b.path == path && b.shown) else {
                continue;
            };
            for event in binding_item_event_names(item) {
                if let Some(action) = match_schedule_event_action(&event) {
                    let duplicate = controls.iter().any(|c: &ScheduleControl| {
                        c.action == action && c.element.path == element.path
                    });
                    if !duplicate {
                        controls.push(ScheduleControl {
                            action,
                            event,
                            element: element.clone(),
                        });
                    }
                }
            }
        }
        controls
    }

    /// Extract schedule names from `CustomTrainingScheduleBinding` / `TrainingCalendarBinding`
    /// records.
    pub(super) fn extract_bound_schedules(reply: &Value) -> Vec<String> {
        const NAME_KEYS: &[&str] = &[
            "ScheduleName",
            "CustomScheduleName",
            "CurrentSchedule",
            "SelectedSchedule",
            "Name",
            "Title",
        ];
        let mut names = Vec::new();
        let Some(records) = reply.get("records").and_then(Value::as_array) else {
            return names;
        };
        for entry in records {
            let Some(rec) = entry.get("record").and_then(Value::as_object) else {
                continue;
            };
            for (key, value) in rec {
                if NAME_KEYS.iter().any(|want| key.eq_ignore_ascii_case(want))
                    && let Some(raw) = value.as_str()
                {
                    let clean = strip_markup(raw);
                    if !clean.is_empty()
                        && !names
                            .iter()
                            .any(|s: &String| s.eq_ignore_ascii_case(&clean))
                    {
                        names.push(clean);
                    }
                }
            }
        }
        names
    }

    /// Select the 7-day week slice from `days`: the week containing the target date when given,
    /// otherwise the first week containing an editable slot (or the first week).
    pub(super) fn select_week_days(
        days: &[CalendarDay],
        target: Option<(u32, u32, u32)>,
    ) -> &[CalendarDay] {
        if days.is_empty() {
            return &[];
        }
        if days.len() <= 7 {
            return days;
        }
        if let Some((year, month, day_num)) = target
            && let Some(run) = month_run(days, (year, month))
            && let Some(offset) = days[run.clone()]
                .iter()
                .position(|cell| cell.number == Some(day_num))
        {
            let start = ((run.start + offset) / 7) * 7;
            return &days[start..(start + 7).min(days.len())];
        }
        for chunk in days.chunks(7) {
            if chunk
                .iter()
                .any(|day| day.slots.iter().any(|(_, btn)| btn.enabled))
            {
                return chunk;
            }
        }
        &days[..7.min(days.len())]
    }

    /// Query `bridge::ui_bindings` in batches of [`UI_BINDINGS_BATCH`], returning `Ok(None)` when
    /// the bridge predates `ui_bindings`.
    fn ui_bindings_batched(paths: &[String]) -> Result<Option<Vec<Value>>, ToolError> {
        if paths.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let mut items = Vec::new();
        for chunk in paths.chunks(UI_BINDINGS_BATCH) {
            let Some(reply) = bridge::ui_bindings(chunk, false)? else {
                return Ok(None);
            };
            if let Some(batch) = reply.get("items").and_then(Value::as_array) {
                items.extend(batch.iter().cloned());
            }
        }
        Ok(Some(items))
    }

    /// Collect shown non-session `SIButton`s on `TrainingOverviewCalendar` and its enclosing
    /// `TrainingScreen` (so toolbar buttons alongside the calendar are also inspected).
    fn training_toolbar_buttons(cal: &str) -> Result<Vec<Element>, ToolError> {
        let mut buttons: Vec<Element> =
            find(json!({ "type": "SIButton", "under": cal, "limit": 200 }))?
                .into_iter()
                .filter(|el| el.shown && !el.under(SESSION_ITEM_ANCHOR))
                .collect();
        if let Some(screen) = find(json!({ "name": TRAINING_SCREEN, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown)
        {
            for el in find(json!({ "type": "SIButton", "under": screen.path, "limit": 200 }))? {
                if el.shown
                    && !el.under(SESSION_ITEM_ANCHOR)
                    && !el.under(SECONDARY_TABS)
                    && !buttons.iter().any(|seen| seen.path == el.path)
                {
                    buttons.push(el);
                }
            }
        }
        Ok(buttons)
    }

    /// Discover non-month `SIDropdown` controls on `TrainingOverviewCalendar` / `TrainingScreen`.
    fn training_schedule_dropdowns(cal: &str) -> Result<Vec<(Element, String)>, ToolError> {
        let mut dropdowns: Vec<Element> =
            shown(json!({ "type": "SIDropdown", "under": cal, "limit": 20 }))?
                .into_iter()
                .filter(|el| {
                    el.name.as_deref() != Some(MONTH_DROPDOWN)
                        && !el.under(MONTH_DROPDOWN)
                        && !el.under(SESSION_ITEM_ANCHOR)
                })
                .collect();
        if dropdowns.is_empty()
            && let Some(screen) = find(json!({ "name": TRAINING_SCREEN, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown)
        {
            dropdowns = shown(json!({ "type": "SIDropdown", "under": screen.path, "limit": 20 }))?
                .into_iter()
                .filter(|el| {
                    el.name.as_deref() != Some(MONTH_DROPDOWN)
                        && !el.under(MONTH_DROPDOWN)
                        && !el.under(SESSION_ITEM_ANCHOR)
                        && !el.under(SECONDARY_TABS)
                })
                .collect();
        }
        let dd_labels = labels(&dropdowns)?;
        Ok(dropdowns
            .into_iter()
            .zip(dd_labels)
            .map(|(el, l)| (el, l.map(|t| strip_markup(&t)).unwrap_or_default()))
            .collect())
    }

    /// Read the current calendar week summary around `target` (or the first editable week).
    fn read_week_summary(cal: &str, target: Option<(u32, u32, u32)>) -> Result<Value, ToolError> {
        let (month_label, days) = read_calendar(cal)?;
        let week_slice = select_week_days(&days, target);
        let mut week_days = Vec::with_capacity(week_slice.len());
        for day in week_slice {
            let mut slots = Vec::with_capacity(day.slots.len());
            for (slot_num, btn) in &day.slots {
                slots.push(json!({
                    "slot": slot_num,
                    "session": slot_name(btn)?,
                    "editable": btn.enabled,
                }));
            }
            week_days.push(json!({
                "day": day.number,
                "column": day.column,
                "slots": slots,
            }));
        }
        Ok(json!({
            "month": month_label,
            "day_count": week_days.len(),
            "days": week_days,
        }))
    }

    #[derive(Debug, Default)]
    struct ScheduleModalResult {
        took_control: Option<&'static str>,
        title: Option<String>,
        message: Option<String>,
        handled: bool,
    }

    /// Handle a `GenericModalDialog` after a weekly training schedule action:
    /// - If a 3-choice delegated training take-control modal opens (`si-visible-tertiary` present),
    ///   answer it through [`answer_take_control`].
    /// - Otherwise confirm the standard modal through
    ///   [`crate::game::club::wait_for_modal_and_handle`] and then check once for a follow-up
    ///   take-control prompt via [`take_control_if_asked`].
    fn handle_schedule_modal(
        take_control: Option<TakeControl>,
    ) -> Result<ScheduleModalResult, ToolError> {
        if !panel_opens(MODAL_DIALOG, MODAL_TRIES)? {
            return Ok(ScheduleModalResult::default());
        }
        let is_take_control = find(json!({ "name": MODAL_DIALOG, "limit": 3 }))?
            .into_iter()
            .next()
            .map(|modal| -> Result<bool, ToolError> {
                Ok(
                    find(json!({ "type": "SIButton", "under": modal.path, "limit": 10 }))?
                        .into_iter()
                        .any(|b| b.shown && b.under("si-visible-tertiary")),
                )
            })
            .transpose()?
            .unwrap_or(false);

        if is_take_control {
            let question = answer_take_control(take_control)?;
            return Ok(ScheduleModalResult {
                took_control: take_control.map(TakeControl::key),
                title: question["title"].as_str().map(str::to_owned),
                message: question["message"].as_str().map(str::to_owned),
                handled: true,
            });
        }

        let (title, message, handled) = crate::game::club::wait_for_modal_and_handle(true)?;
        let took_control = take_control_if_asked(take_control)?;
        Ok(ScheduleModalResult {
            took_control,
            title,
            message,
            handled,
        })
    }

    /// Open a schedule `SIDropdown`, select the option matching `want`, and read the label back.
    fn pick_schedule_dropdown(
        cal: &str,
        dropdown: &Element,
        before: &str,
        want: &str,
    ) -> Result<(String, String, bool), ToolError> {
        press(dropdown)?;
        let options = poll_for(MENU_TRIES, || {
            let rows = shown(json!({ "type": "DropdownRow", "limit": 40 }))?;
            if !rows.is_empty() {
                return Ok(Some(rows));
            }
            if let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            {
                let texts = shown(json!({ "type": "SIText", "under": menu.path, "limit": 40 }))?;
                if !texts.is_empty() {
                    return Ok(Some(texts));
                }
            }
            Ok(None)
        })?
        .ok_or_else(|| {
            not_confirmed(
                TRAINING_CALENDAR,
                "the training schedule dropdown did not open any options",
            )
        })?;

        let mut option_labels: Vec<Option<String>> = Vec::with_capacity(options.len());
        let has_direct_text = options.iter().any(|el| plain(el).is_some());
        if has_direct_text {
            for el in &options {
                option_labels.push(plain(el));
            }
        } else {
            option_labels = labels(&options)?;
        }

        let needle = want.trim().to_lowercase();
        let matched = options
            .iter()
            .zip(&option_labels)
            .find(|(_, label)| {
                label
                    .as_deref()
                    .is_some_and(|t| strip_markup(t).to_lowercase() == needle)
            })
            .or_else(|| {
                options.iter().zip(&option_labels).find(|(_, label)| {
                    label
                        .as_deref()
                        .is_some_and(|t| strip_markup(t).to_lowercase().contains(&needle))
                })
            });

        let Some((option_el, matched_raw)) = matched else {
            let keep = options
                .iter()
                .zip(&option_labels)
                .find(|(_, label)| {
                    label
                        .as_deref()
                        .is_some_and(|t| strip_markup(t).eq_ignore_ascii_case(before))
                })
                .map(|(el, _)| el)
                .or_else(|| options.iter().find(|o| o.enabled));
            if let Some(fallback) = keep {
                let _ = press(fallback);
            }
            let offered: Vec<String> = option_labels
                .into_iter()
                .flatten()
                .map(|t| strip_markup(&t))
                .collect();
            return Err(ToolError::invalid(
                format!("{want:?} is not an available training schedule option"),
                "Pass one of the listed training schedules.",
            )
            .with_details(json!({ "options": offered })));
        };

        let matched_label = matched_raw
            .as_deref()
            .map(strip_markup)
            .unwrap_or_else(|| want.to_owned());
        press(option_el)?;
        let (_, after) = read_until(
            READ_BACK_TRIES,
            || {
                Ok(training_schedule_dropdowns(cal)?
                    .into_iter()
                    .find(|(el, _)| el.path == dropdown.path)
                    .map(|(_, l)| l)
                    .unwrap_or_default())
            },
            |after: &String| {
                let lower = after.to_lowercase();
                lower == matched_label.to_lowercase() || lower.contains(&needle)
            },
        )?;
        let changed = !after.eq_ignore_ascii_case(before);
        Ok((matched_label, after, changed))
    }

    fn schedule_actions_json(
        controls: &[ScheduleControl],
        control_labels: &[Option<String>],
        dropdowns: &[(Element, String)],
    ) -> Vec<Value> {
        let mut out: Vec<Value> = controls
            .iter()
            .zip(control_labels)
            .map(|(ctrl, lbl)| {
                json!({
                    "action": ctrl.action,
                    "event": ctrl.event,
                    "enabled": ctrl.element.enabled,
                    "label": lbl.as_deref().map(strip_markup),
                    "path": ctrl.element.path,
                })
            })
            .collect();
        if let Some((dd, label)) = dropdowns.first() {
            out.push(json!({
                "action": "select_schedule",
                "event": "SIDropdown",
                "enabled": dd.enabled,
                "label": label,
                "path": dd.path,
            }));
        }
        out
    }

    pub(super) fn run(arguments: &Value) -> ToolResult {
        let action_raw = arguments
            .get("action")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("read");
        let action = ScheduleAction::parse(action_raw).ok_or_else(|| {
            ToolError::invalid(
                format!("unknown training schedule action {action_raw:?}"),
                "Pass action as read, select_schedule, copy_week, paste_week, reset_week, clear_week, create_custom, or delete_custom.",
            )
        })?;

        let date = match arguments.get("date").and_then(Value::as_str).map(str::trim) {
            Some(text) if !text.is_empty() => {
                Some(super::super::profile::parse_date(text).ok_or_else(|| {
                    ToolError::invalid(
                        format!("date {text:?} is not a calendar date"),
                        "Pass date as YYYY-MM-DD, e.g. 2029-12-10.",
                    )
                })?)
            }
            _ => None,
        };
        let date_text = date.map(|(y, m, d)| format!("{y:04}-{m:02}-{d:02}"));

        let schedule_arg = arguments
            .get("schedule")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let take_control = match arguments.get("take_control").and_then(Value::as_str) {
            Some(text) => Some(TakeControl::parse(text).ok_or_else(|| {
                ToolError::invalid(
                    format!("take_control {text:?} is not once or all"),
                    "Pass take_control \"once\" or \"all\".",
                )
            })?),
            None => None,
        };

        let confirm = arguments
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if action == ScheduleAction::SelectSchedule && confirm && schedule_arg.is_none() {
            return Err(ToolError::invalid(
                "schedule is required for action \"select_schedule\" when confirm is true",
                "Pass schedule as the preset or custom schedule label to select.",
            ));
        }

        close_session_card()?;
        let cal = calendar_path()?;
        if let Some((year, month, _day)) = date {
            show_month(&cal, (year, month))?;
        }

        let buttons = training_toolbar_buttons(&cal)?;
        let paths: Vec<String> = buttons.iter().map(|b| b.path.clone()).collect();
        let binding_items = ui_bindings_batched(&paths)?;
        let bindings_supported = binding_items.is_some();
        let controls = discover_schedule_actions(&buttons, binding_items.as_deref().unwrap_or(&[]));
        let control_elements: Vec<Element> = controls.iter().map(|c| c.element.clone()).collect();
        let control_labels = labels(&control_elements)?;

        let dropdowns = training_schedule_dropdowns(&cal)?;
        let mut bound_schedules: Vec<String> = Vec::new();
        if bindings_supported {
            for filter in ["CustomTrainingSchedule", "TrainingCalendar"] {
                if let Some(reply) = bridge::ui_bound_records(Some(filter), &[])? {
                    for name in extract_bound_schedules(&reply) {
                        if !bound_schedules
                            .iter()
                            .any(|s| s.eq_ignore_ascii_case(&name))
                        {
                            bound_schedules.push(name);
                        }
                    }
                }
            }
        }

        let available_actions = schedule_actions_json(&controls, &control_labels, &dropdowns);
        let dropdowns_json: Vec<Value> = dropdowns
            .iter()
            .map(|(el, label)| {
                json!({
                    "label": label,
                    "enabled": el.enabled,
                    "path": el.path,
                })
            })
            .collect();
        let week_before = read_week_summary(&cal, date)?;

        if action == ScheduleAction::Read || !confirm {
            let ready = match action {
                ScheduleAction::Read => true,
                ScheduleAction::SelectSchedule => dropdowns.iter().any(|(dd, _)| dd.enabled),
                other => controls
                    .iter()
                    .any(|c| c.action == other.as_str() && c.element.enabled),
            };
            return Ok(json!({
                "action": action.as_str(),
                "confirmed": false,
                "date": date_text,
                "schedule": schedule_arg,
                "ready": ready,
                "available_actions": available_actions,
                "schedule_dropdowns": dropdowns_json,
                "bound_schedules": bound_schedules,
                "week": week_before,
            }));
        }

        match action {
            ScheduleAction::Read => unreachable!(),
            ScheduleAction::SelectSchedule => {
                let want = schedule_arg.expect("validated non-empty schedule above");
                let Some((dropdown, before)) = dropdowns.iter().find(|(dd, _)| dd.enabled) else {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        "no enabled training schedule dropdown is available on the current calendar view",
                        "Check if general training is delegated or inspect available_actions.",
                    )
                    .with_details(json!({
                        "available_actions": available_actions,
                        "schedule_dropdowns": dropdowns_json,
                    })));
                };
                let (matched, after, changed) =
                    pick_schedule_dropdown(&cal, dropdown, before, want)?;
                let modal = handle_schedule_modal(take_control)?;
                let week_after = read_week_summary(&cal, date)?;
                Ok(json!({
                    "action": action.as_str(),
                    "confirmed": true,
                    "date": date_text,
                    "schedule": matched,
                    "before": before,
                    "after": after,
                    "changed": changed,
                    "took_control": modal.took_control,
                    "modal": modal.handled.then(|| json!({
                        "title": modal.title,
                        "message": modal.message,
                    })),
                    "available_actions": available_actions,
                    "week": week_after,
                }))
            }
            ScheduleAction::CopyWeek
            | ScheduleAction::PasteWeek
            | ScheduleAction::ResetWeek
            | ScheduleAction::ClearWeek => {
                let target_key = action.as_str();
                let Some(ctrl) = controls.iter().find(|c| c.action == target_key) else {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "training schedule action {target_key:?} is unavailable on the current calendar view"
                        ),
                        "Check available_actions for the controls bound on this view.",
                    )
                    .with_details(json!({
                        "available_actions": available_actions,
                        "schedule_dropdowns": dropdowns_json,
                    })));
                };
                if !ctrl.element.enabled {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "training schedule action {target_key:?} ({}) is currently disabled",
                            ctrl.event
                        ),
                        "Ensure the target week is editable (and a week has been copied before paste_week).",
                    )
                    .with_details(json!({
                        "event": ctrl.event,
                        "available_actions": available_actions,
                    })));
                }
                press(&ctrl.element)?;
                let modal = handle_schedule_modal(take_control)?;
                pause();
                let week_after = read_week_summary(&cal, date)?;
                Ok(json!({
                    "action": target_key,
                    "confirmed": true,
                    "event": ctrl.event,
                    "date": date_text,
                    "took_control": modal.took_control,
                    "modal": modal.handled.then(|| json!({
                        "title": modal.title,
                        "message": modal.message,
                    })),
                    "available_actions": available_actions,
                    "week": week_after,
                }))
            }
            ScheduleAction::CreateCustom => {
                let Some(ctrl) = controls.iter().find(|c| c.action == "create_custom") else {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        "custom training schedule creation is unavailable on the current calendar view",
                        "Check available_actions for the controls bound on this view.",
                    )
                    .with_details(json!({ "available_actions": available_actions })));
                };
                if !ctrl.element.enabled {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "custom training schedule creation ({}) is currently disabled",
                            ctrl.event
                        ),
                        "Check if general training is delegated or another schedule editor is open.",
                    )
                    .with_details(json!({
                        "event": ctrl.event,
                        "available_actions": available_actions,
                    })));
                }
                press(&ctrl.element)?;
                pause();

                let mut named = None;
                if let Some(name) = schedule_arg
                    && let Some(field) = shown(json!({ "type": "TextField", "limit": 10 }))?
                        .into_iter()
                        .find(|f| f.enabled)
                {
                    bridge::ui_set_value(&field.path, json!(name))?;
                    pause();
                    named = Some(name.to_owned());
                }

                let mut saved_event = None;
                let after_buttons = training_toolbar_buttons(&cal)?;
                let after_paths: Vec<String> =
                    after_buttons.iter().map(|b| b.path.clone()).collect();
                if let Some(after_items) = ui_bindings_batched(&after_paths)? {
                    let after_controls = discover_schedule_actions(&after_buttons, &after_items);
                    if let Some(save) = after_controls
                        .into_iter()
                        .find(|c| c.action == "save_custom" && c.element.enabled)
                    {
                        press(&save.element)?;
                        saved_event = Some(save.event);
                    }
                }
                let modal = handle_schedule_modal(take_control)?;
                pause();
                let week_after = read_week_summary(&cal, date)?;
                Ok(json!({
                    "action": "create_custom",
                    "confirmed": true,
                    "event": ctrl.event,
                    "saved_event": saved_event,
                    "schedule": named.or_else(|| schedule_arg.map(str::to_owned)),
                    "date": date_text,
                    "took_control": modal.took_control,
                    "modal": modal.handled.then(|| json!({
                        "title": modal.title,
                        "message": modal.message,
                    })),
                    "available_actions": available_actions,
                    "week": week_after,
                }))
            }
            ScheduleAction::DeleteCustom => {
                if let Some(want) = schedule_arg
                    && let Some((dd, before)) = dropdowns.iter().find(|(dd, _)| dd.enabled)
                    && !before.eq_ignore_ascii_case(want)
                {
                    let _ = pick_schedule_dropdown(&cal, dd, before, want)?;
                    pause();
                }
                let Some(ctrl) = controls.iter().find(|c| c.action == "delete_custom") else {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        "custom training schedule deletion is unavailable on the current calendar view",
                        "Select a custom schedule first or check available_actions.",
                    )
                    .with_details(json!({ "available_actions": available_actions })));
                };
                if !ctrl.element.enabled {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "custom training schedule deletion ({}) is currently disabled",
                            ctrl.event
                        ),
                        "Only custom schedules can be deleted; select a custom schedule first.",
                    )
                    .with_details(json!({
                        "event": ctrl.event,
                        "available_actions": available_actions,
                    })));
                }
                press(&ctrl.element)?;
                let modal = handle_schedule_modal(take_control)?;
                pause();
                let week_after = read_week_summary(&cal, date)?;
                Ok(json!({
                    "action": "delete_custom",
                    "confirmed": true,
                    "event": ctrl.event,
                    "schedule": schedule_arg,
                    "date": date_text,
                    "took_control": modal.took_control,
                    "modal": modal.handled.then(|| json!({
                        "title": modal.title,
                        "message": modal.message,
                    })),
                    "available_actions": available_actions,
                    "week": week_after,
                }))
            }
        }
    }
}

/// The `game_training_schedule_manage` tool: inspect or manage full weekly training schedules on
/// `TrainingScreen` / `TrainingOverviewCalendar` (select schedule preset, copy/paste/reset/clear
/// week, create/delete custom schedule).
#[allow(dead_code)] // Wired into tools/mod.rs in the follow-up integration commit.
pub fn training_schedule_manage(arguments: &Value) -> ToolResult {
    schedule_manage::run(arguments)
}

#[allow(dead_code)] // Wired into tools/mod.rs in the follow-up integration commit.
mod coaches_manage {
    use super::*;
    use crate::game::labels;
    use crate::game::ui::{self, common_prefix, matches_any, open_panels};

    const COACHES_STEP: &str = "TrainingCoaches";
    const COACHES_TAB_LABELS: [&str; 5] = [
        "Tarefas de Preparadores",
        "Coach Assignments",
        "Preparadores",
        "Treinadores",
        "Coaches",
    ];
    const COACHES_ANCHORS: [&str; 6] = [
        "TrainingCoachAssignmentsTool",
        "TrainingCoachAssignment",
        "CoachAssignments",
        "TrainingCoachesCard",
        "TrainingCoachesTool",
        "CoachesCard",
    ];
    pub(super) const EVENT_ASSISTANT_ASSIGN: &str = "EventFmxAssistantAssignCoaches";
    pub(super) const EVENT_CLEAR_COACHES: &str = "EventFmxClearCoaches";
    pub(super) const EVENT_ASSIGN_COACH: &str = "EventFmxAssignCoach";
    pub(super) const EVENT_UNASSIGN_COACH: &str = "EventFmxUnassignCoach";

    const COACH_ASSIGNMENT_REF: &str = "CoachAssignmentReference";
    const CATEGORY_RATINGS_REF: &str = "TrainingCategoryCoachRatingsReference";
    const CATEGORY_WORKLOADS_REF: &str = "TrainingCategoryWorkloadsReference";

    /// Actions supported by `game_training_coaches_manage`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum CoachAction {
        Read,
        AssistantAssign,
        Clear,
        Assign,
        Unassign,
    }

    impl CoachAction {
        pub(super) fn parse(text: &str) -> Option<Self> {
            match text.trim().to_ascii_lowercase().as_str() {
                "read" => Some(Self::Read),
                "assistant_assign" => Some(Self::AssistantAssign),
                "clear" => Some(Self::Clear),
                "assign" => Some(Self::Assign),
                "unassign" => Some(Self::Unassign),
                _ => None,
            }
        }

        pub(super) fn as_str(self) -> &'static str {
            match self {
                Self::Read => "read",
                Self::AssistantAssign => "assistant_assign",
                Self::Clear => "clear",
                Self::Assign => "assign",
                Self::Unassign => "unassign",
            }
        }

        pub(super) fn event_name(self) -> Option<&'static str> {
            match self {
                Self::Read => None,
                Self::AssistantAssign => Some(EVENT_ASSISTANT_ASSIGN),
                Self::Clear => Some(EVENT_CLEAR_COACHES),
                Self::Assign => Some(EVENT_ASSIGN_COACH),
                Self::Unassign => Some(EVENT_UNASSIGN_COACH),
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(super) enum CategoryTarget {
        Index(usize),
        Label(String),
    }

    impl CategoryTarget {
        fn parse(value: Option<&Value>) -> Result<Option<Self>, ToolError> {
            match value {
                None | Some(Value::Null) => Ok(None),
                Some(Value::Number(n)) if n.as_u64().is_some() => {
                    Ok(Some(Self::Index(n.as_u64().unwrap() as usize)))
                }
                Some(Value::String(s)) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        Err(ToolError::invalid(
                            "category must be a non-empty label or 0-based index",
                            "Pass category as a category name (e.g. \"Attacking\") or 0-based index.",
                        ))
                    } else {
                        Ok(Some(Self::Label(trimmed.to_owned())))
                    }
                }
                Some(_) => Err(ToolError::invalid(
                    "category must be a non-empty string or 0-based integer index",
                    "Pass category as a category name or 0-based index.",
                )),
            }
        }

        fn as_json(&self) -> Value {
            match self {
                Self::Index(i) => json!(i),
                Self::Label(s) => json!(s),
            }
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct CoachCategory {
        pub(super) name: String,
        pub(super) rating: Option<Value>,
        pub(super) workload: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct CoachCell {
        pub(super) category_index: usize,
        pub(super) category: String,
        pub(super) assigned: bool,
        pub(super) enabled: bool,
        pub(super) toggle_path: Option<String>,
        pub(super) assign_button: Option<Element>,
        pub(super) unassign_button: Option<Element>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct CoachRow {
        pub(super) name: String,
        pub(super) role: Option<String>,
        pub(super) workload: Option<String>,
        pub(super) row_path: Option<String>,
        pub(super) select_path: Option<String>,
        pub(super) assigned_categories: Vec<String>,
        pub(super) cells: Vec<CoachCell>,
    }

    #[derive(Clone, Debug, Default)]
    struct CoachButtons {
        assistant_assign: Vec<Element>,
        clear: Vec<Element>,
        assign: Vec<Element>,
        unassign: Vec<Element>,
    }

    struct CoachesSnapshot {
        coaches: Vec<CoachRow>,
        categories: Vec<CoachCategory>,
        buttons: CoachButtons,
        available_actions: Vec<Value>,
    }

    /// The card-level `EventFmxAssignCoach` / `EventFmxUnassignCoach` buttons among `buttons`:
    /// those outside every coach's row. A button inside a row acts on that row's cell, whichever
    /// coach was selected, so only these may act on the selection.
    pub(super) fn card_level_buttons(coaches: &[CoachRow], buttons: &[Element]) -> Vec<Element> {
        let in_a_row = |b: &Element| {
            coaches.iter().any(|row| {
                row.row_path
                    .as_deref()
                    .is_some_and(|r| b.path.starts_with(&format!("{r}/")))
            })
        };
        buttons.iter().filter(|b| !in_a_row(b)).cloned().collect()
    }

    /// Whether `apply` could act on coach `coach`'s `category`: its own cell's control when the
    /// row is mapped (the action's button, else its toggle), otherwise an enabled card-level
    /// button (`buttons` are the action's). The preview reports this as `ready`; the apply path
    /// refuses exactly when it is false.
    pub(super) fn cell_ready(
        coaches: &[CoachRow],
        coach: usize,
        category: usize,
        assign: bool,
        buttons: &[Element],
    ) -> bool {
        match coaches[coach].cells.get(category) {
            Some(cell) => {
                let button = if assign {
                    cell.assign_button.as_ref()
                } else {
                    cell.unassign_button.as_ref()
                };
                match button {
                    Some(b) => b.enabled,
                    None => cell.toggle_path.is_some() && cell.enabled,
                }
            }
            None => card_level_buttons(coaches, buttons)
                .iter()
                .any(|b| b.enabled),
        }
    }

    impl CoachesSnapshot {
        fn action_buttons(&self, action: CoachAction) -> &[Element] {
            if action == CoachAction::Assign {
                &self.buttons.assign
            } else {
                &self.buttons.unassign
            }
        }

        fn coaches_json(&self) -> Vec<Value> {
            self.coaches
                .iter()
                .map(|row| {
                    let cells: Vec<Value> = row
                        .cells
                        .iter()
                        .map(|c| {
                            json!({
                                "index": c.category_index,
                                "category": c.category,
                                "assigned": c.assigned,
                                "enabled": c.enabled,
                            })
                        })
                        .collect();
                    json!({
                        "name": row.name,
                        "role": row.role,
                        "workload": row.workload,
                        "assigned_categories": row.assigned_categories,
                        "cells": cells,
                    })
                })
                .collect()
        }

        fn categories_json(&self) -> Vec<Value> {
            self.categories
                .iter()
                .enumerate()
                .map(|(index, cat)| {
                    json!({
                        "index": index,
                        "name": cat.name,
                        "rating": cat.rating,
                        "workload": cat.workload,
                    })
                })
                .collect()
        }

        fn state_json(&self) -> Value {
            json!({
                "coaches": self.coaches_json(),
                "categories": self.categories_json(),
            })
        }
    }

    /// Extract a `(parent_label, tab_label)` hint for the Coaches tab from `ui_bindings(subtabs: true)`.
    pub(super) fn coaches_subtab_hint(reply: &Value) -> Option<(Option<String>, String)> {
        let subtabs = reply.get("subtabs")?.as_array()?;
        for entry in subtabs {
            let label = entry
                .get("label")
                .and_then(Value::as_str)
                .map(strip_markup)
                .filter(|s| !s.is_empty());
            let action = entry.get("action").and_then(Value::as_str).unwrap_or("");
            let parent = entry
                .get("parent")
                .and_then(Value::as_str)
                .map(strip_markup)
                .filter(|s| !s.is_empty());
            let matches_action = action.to_ascii_lowercase().contains("coach");
            let matches_label = label.as_deref().is_some_and(|lbl| {
                matches_any(lbl, &COACHES_TAB_LABELS)
                    || COACHES_TAB_LABELS
                        .iter()
                        .any(|c| lbl.to_lowercase().contains(&c.to_lowercase()))
            });
            if (matches_action || matches_label)
                && let Some(lbl) = label
            {
                return Some((parent, lbl));
            }
        }
        None
    }

    fn record_str(rec: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
        for want in keys {
            for (k, v) in rec {
                if k.eq_ignore_ascii_case(want)
                    && let Some(raw) = v.as_str()
                {
                    let clean = strip_markup(raw);
                    if !clean.is_empty() {
                        return Some(clean);
                    }
                }
            }
        }
        None
    }

    fn record_val(rec: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<Value> {
        for want in keys {
            for (k, v) in rec {
                if k.eq_ignore_ascii_case(want) && !v.is_null() {
                    return Some(match v {
                        Value::String(s) => json!(strip_markup(s)),
                        other => other.clone(),
                    });
                }
            }
        }
        None
    }

    /// Parse training categories, coach star ratings, and workloads from bound records
    /// (`TrainingCategoryCoachRatingsReference` and `TrainingCategoryWorkloadsReference`).
    pub(super) fn parse_bound_categories(
        ratings_reply: Option<&Value>,
        workloads_reply: Option<&Value>,
    ) -> Vec<CoachCategory> {
        const NAME_KEYS: &[&str] = &[
            "CategoryName",
            "Category",
            "TrainingCategory",
            "Name",
            "Title",
            "Label",
        ];
        const RATING_KEYS: &[&str] = &[
            "Rating",
            "Stars",
            "StarRating",
            "CoachRating",
            "Quality",
            "Value",
        ];
        const WORKLOAD_KEYS: &[&str] = &["Workload", "Load", "WorkloadText", "Intensity", "Level"];

        let mut categories: Vec<CoachCategory> = Vec::new();
        if let Some(records) = ratings_reply
            .and_then(|r| r.get("records"))
            .and_then(Value::as_array)
        {
            for entry in records {
                let Some(rec) = entry.get("record").and_then(Value::as_object) else {
                    continue;
                };
                let Some(name) = record_str(rec, NAME_KEYS) else {
                    continue;
                };
                let rating = record_val(rec, RATING_KEYS);
                let workload = record_str(rec, WORKLOAD_KEYS);
                if let Some(existing) = categories
                    .iter_mut()
                    .find(|c| c.name.eq_ignore_ascii_case(&name))
                {
                    if existing.rating.is_none() {
                        existing.rating = rating;
                    }
                    if existing.workload.is_none() {
                        existing.workload = workload;
                    }
                } else {
                    categories.push(CoachCategory {
                        name,
                        rating,
                        workload,
                    });
                }
            }
        }
        if let Some(records) = workloads_reply
            .and_then(|r| r.get("records"))
            .and_then(Value::as_array)
        {
            for entry in records {
                let Some(rec) = entry.get("record").and_then(Value::as_object) else {
                    continue;
                };
                let Some(name) = record_str(rec, NAME_KEYS) else {
                    continue;
                };
                let workload = record_str(rec, WORKLOAD_KEYS);
                if let Some(existing) = categories
                    .iter_mut()
                    .find(|c| c.name.eq_ignore_ascii_case(&name))
                {
                    if workload.is_some() {
                        existing.workload = workload;
                    }
                } else {
                    categories.push(CoachCategory {
                        name,
                        rating: None,
                        workload,
                    });
                }
            }
        }
        categories
    }

    /// Parse coach assignment records from `CoachAssignmentReference` bound records.
    pub(super) fn parse_bound_coaches(assignments_reply: Option<&Value>) -> Vec<CoachRow> {
        const COACH_KEYS: &[&str] = &[
            "CoachName",
            "PersonName",
            "StaffName",
            "Name",
            "FullName",
            "DisplayName",
            "ShortName",
        ];
        const ROLE_KEYS: &[&str] = &["Job", "JobTitle", "Role", "RoleName", "Position"];
        const WORKLOAD_KEYS: &[&str] = &["Workload", "CoachingWorkload", "Load", "WorkloadText"];
        const CATEGORY_KEYS: &[&str] = &["CategoryName", "Category", "TrainingCategory"];
        const META_BOOL_KEYS: &[&str] = &[
            "Enabled",
            "Shown",
            "IsValid",
            "Selected",
            "IsAssigned",
            "Assigned",
            "CanAssign",
            "CanUnassign",
        ];

        let mut coaches: Vec<CoachRow> = Vec::new();
        let Some(records) = assignments_reply
            .and_then(|r| r.get("records"))
            .and_then(Value::as_array)
        else {
            return coaches;
        };

        for entry in records {
            let Some(rec) = entry.get("record").and_then(Value::as_object) else {
                continue;
            };
            let Some(name) = record_str(rec, COACH_KEYS) else {
                continue;
            };
            let role = record_str(rec, ROLE_KEYS);
            let workload = record_str(rec, WORKLOAD_KEYS);
            let mut assigned_cats: Vec<String> = Vec::new();

            if let Some(cat) = record_str(rec, CATEGORY_KEYS) {
                let is_assigned = rec
                    .iter()
                    .find(|(k, _)| {
                        k.eq_ignore_ascii_case("Assigned") || k.eq_ignore_ascii_case("IsAssigned")
                    })
                    .and_then(|(_, v)| v.as_bool())
                    .unwrap_or(true);
                if is_assigned {
                    assigned_cats.push(cat);
                }
            }
            for (k, v) in rec {
                if k.eq_ignore_ascii_case("Categories")
                    || k.eq_ignore_ascii_case("AssignedCategories")
                {
                    if let Some(arr) = v.as_array() {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                let clean = strip_markup(s);
                                if !clean.is_empty()
                                    && !assigned_cats
                                        .iter()
                                        .any(|seen| seen.eq_ignore_ascii_case(&clean))
                                {
                                    assigned_cats.push(clean);
                                }
                            }
                        }
                    } else if let Some(s) = v.as_str() {
                        for part in s.split(',') {
                            let clean = strip_markup(part);
                            if !clean.is_empty()
                                && !assigned_cats
                                    .iter()
                                    .any(|seen| seen.eq_ignore_ascii_case(&clean))
                            {
                                assigned_cats.push(clean);
                            }
                        }
                    }
                } else if v.as_bool() == Some(true)
                    && !META_BOOL_KEYS.iter().any(|m| k.eq_ignore_ascii_case(m))
                    && !assigned_cats
                        .iter()
                        .any(|seen| seen.eq_ignore_ascii_case(k))
                {
                    assigned_cats.push(k.clone());
                }
            }

            if let Some(existing) = coaches.iter_mut().find(|c| same_player(&c.name, &name)) {
                if existing.role.is_none() {
                    existing.role = role;
                }
                if existing.workload.is_none() {
                    existing.workload = workload;
                }
                for cat in assigned_cats {
                    if !existing
                        .assigned_categories
                        .iter()
                        .any(|seen| seen.eq_ignore_ascii_case(&cat))
                    {
                        existing.assigned_categories.push(cat);
                    }
                }
            } else {
                coaches.push(CoachRow {
                    name,
                    role,
                    workload,
                    row_path: None,
                    select_path: None,
                    assigned_categories: assigned_cats,
                    cells: Vec::new(),
                });
            }
        }
        coaches
    }

    /// Each coach name's own row: the deepest container holding that name and no other. A row
    /// is one segment below where its name parts from the nearest other name, so a name shown
    /// twice elsewhere on the card (live 2026-12-09: the first coach again, outside the table)
    /// gets a row of its own instead of widening every row to the whole card.
    pub(super) fn row_prefix_for_coaches(coach_elements: &[&Element]) -> Vec<String> {
        coach_elements
            .iter()
            .enumerate()
            .map(|(index, el)| {
                let segments: Vec<&str> = el.path.split('/').collect();
                let shared = coach_elements
                    .iter()
                    .enumerate()
                    .filter(|(other, _)| *other != index)
                    .map(|(_, other)| shared_segments(&el.path, &other.path))
                    .max();
                let take = match shared {
                    Some(shared) => shared + 1,
                    // A lone name: its row is two levels up (name template, then the row).
                    None => segments.len().saturating_sub(2),
                };
                segments[..take.clamp(1, segments.len())].join("/")
            })
            .collect()
    }

    /// The first path segment of `path` below `prefix`: the column a cell sits in inside its row.
    fn column_key(prefix: &str, path: &str) -> Option<String> {
        path.strip_prefix(prefix)?
            .strip_prefix('/')?
            .split('/')
            .next()
            .map(str::to_owned)
    }

    /// The container a row's cells sit in: below `prefix`, past any wrapper every one of
    /// `items` shares (FM 27's `StreamedTable` rows nest their cells a few containers below the
    /// row root, e.g. `t/{row}/0/1/0/{column}/...`). The deepest container still holding all
    /// of them, so each lands in its own column; `prefix` itself when there are fewer than two
    /// to compare. A row whose checkboxes share a column beside other columns still reads two
    /// in one column and is refused by [`row_columns`].
    pub(super) fn cells_container(prefix: &str, items: &[&Element]) -> String {
        if items.len() < 2 {
            return prefix.to_owned();
        }
        let shared = common_prefix(items.iter().map(|el| el.path.as_str()));
        let below = shared == prefix || shared.starts_with(&format!("{prefix}/"));
        if below && items.iter().all(|el| el.path != shared) {
            shared
        } else {
            prefix.to_owned()
        }
    }

    /// The toggles of each coach row, with the container they are counted under. A row's toggles
    /// are those under its own row; when no row holds any (names and checkboxes in separate
    /// containers), the toggles are split into one equal group per row, at the shallowest depth
    /// that does so, in tree order. `None` for a row whose toggles cannot be told apart.
    pub(super) fn partition_row_toggles<'a>(
        names: &[String],
        row_prefixes: &[String],
        toggles: &'a [Element],
    ) -> Vec<Option<(String, Vec<&'a Element>)>> {
        let shown: Vec<&Element> = toggles.iter().filter(|t| t.shown).collect();
        let under: Vec<(String, Vec<&Element>)> = row_prefixes
            .iter()
            .map(|prefix| {
                let slash = format!("{prefix}/");
                (
                    prefix.clone(),
                    shown
                        .iter()
                        .copied()
                        .filter(|t| t.path.starts_with(&slash))
                        .collect(),
                )
            })
            .collect();
        if shown.is_empty() || under.iter().any(|(_, row)| !row.is_empty()) {
            return under.into_iter().map(Some).collect();
        }
        // One row per coach: of a name shown twice, the one nearest the other names' rows.
        let nearness = |index: usize| -> usize {
            row_prefixes
                .iter()
                .enumerate()
                .filter(|(other, _)| !same_player(&names[*other], &names[index]))
                .map(|(_, other)| shared_segments(&row_prefixes[index], other))
                .max()
                .unwrap_or(0)
        };
        let table: Vec<usize> = (0..names.len())
            .filter(|&index| {
                (0..names.len())
                    .filter(|&other| same_player(&names[other], &names[index]))
                    .max_by_key(|&other| (nearness(other), usize::MAX - other))
                    == Some(index)
            })
            .collect();
        let rows = table.len();
        let deepest = shown
            .iter()
            .map(|t| t.path.split('/').count())
            .max()
            .unwrap_or(0);
        for depth in 1..deepest {
            let mut groups: Vec<(String, Vec<&Element>)> = Vec::new();
            for toggle in &shown {
                let segments: Vec<&str> = toggle.path.split('/').collect();
                let key = segments[..depth.min(segments.len())].join("/");
                match groups.iter_mut().find(|(prefix, _)| *prefix == key) {
                    Some((_, group)) => group.push(toggle),
                    None => groups.push((key, vec![toggle])),
                }
            }
            if groups.len() == rows && groups.iter().all(|(_, g)| g.len() == groups[0].1.len()) {
                let mut groups = groups.into_iter();
                return (0..names.len())
                    .map(|index| {
                        if table.contains(&index) {
                            groups.next()
                        } else {
                            Some((row_prefixes[index].clone(), Vec::new()))
                        }
                    })
                    .collect();
            }
            if groups.len() > rows {
                break;
            }
        }
        vec![None; names.len()]
    }

    /// The column key of each training category in a row whose cells sit under `prefix`. The
    /// header's columns when the row's toggles sit in them; otherwise the row's own distinct
    /// columns, in order, when there is exactly one per category. `None` when the row's
    /// checkboxes cannot be matched one to one with the categories: no "Category 9" is invented.
    fn row_columns(
        prefix: &str,
        row_toggles: &[&Element],
        header_keys: Option<&[String]>,
        categories: usize,
    ) -> Option<Vec<String>> {
        let mut keys: Vec<String> = Vec::new();
        for toggle in row_toggles {
            let key = column_key(prefix, &toggle.path)?;
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        if keys.len() != row_toggles.len() {
            // Two checkboxes in one column: not a one-per-category row.
            return None;
        }
        if let Some(header) = header_keys
            && header.len() == categories
            && keys.iter().all(|key| header.contains(key))
        {
            return Some(header.to_vec());
        }
        if categories != 0 && keys.len() != categories {
            return None;
        }
        // The three control-type queries are concatenated, not necessarily in sibling order.
        // On separately indexed header/body panes only ordinal column positions are shared.
        if keys.iter().all(|key| key.parse::<usize>().is_ok()) {
            keys.sort_by_cached_key(|key| key.parse::<usize>().ok());
        }
        Some(keys)
    }

    fn is_coach_name_element(el: &Element) -> bool {
        el.shown
            && plain(el).is_some()
            && (el.name.as_deref() == Some("primary-text")
                || el.name.as_deref() == Some("CoachName")
                || el.under("staff-name-button-template")
                || el.under("person-name-button-template")
                || el.under("player-name-button-template")
                || el.under("CoachName")
                || (el.text.as_deref().is_some_and(|t| t.contains("<link="))
                    && el.ancestors.iter().any(|a| a.contains("player_non-cell"))))
    }

    fn is_coach_column(label: &str) -> bool {
        ["Coach", "Coaches", "Preparador", "Staff"]
            .iter()
            .any(|name| label.trim().eq_ignore_ascii_case(name))
    }

    fn is_category_header_element(el: &Element) -> bool {
        el.shown
            && plain(el).is_some()
            && (el.under("CategoryHeader")
                || el.under("ColumnHeader")
                || el.under("TIFO-TableHeaderTemplate")
                || el.ancestors.first().map(String::as_str) == Some("Header"))
    }

    /// Combine UI elements (`SIText`s, `Toggle`s, per-row `EventFmxAssignCoach` /
    /// `EventFmxUnassignCoach` `SIButton`s) with bound records into unified coach rows and
    /// category columns.
    pub(super) fn merge_coaches_and_categories(
        texts: &[Element],
        toggles: &[Element],
        assign_buttons: &[Element],
        unassign_buttons: &[Element],
        bound_coaches: Vec<CoachRow>,
        mut categories: Vec<CoachCategory>,
    ) -> (Vec<CoachRow>, Vec<CoachCategory>) {
        // The pinned name header can be visited last and in a different subtree. Exclude it
        // before both counting categories and inferring the common parent of their columns.
        categories.retain(|c| !is_coach_column(&c.name));
        let mut header_els: Vec<&Element> = Vec::new();
        for el in texts.iter().filter(|el| is_category_header_element(el)) {
            if let Some(name) = plain(el)
                && !is_coach_column(&name)
                && !header_els
                    .iter()
                    .any(|h| plain(h).is_some_and(|h| h.eq_ignore_ascii_case(&name)))
            {
                header_els.push(el);
            }
        }
        let header_prefix = (header_els.len() >= 2)
            .then(|| common_prefix(header_els.iter().map(|h| h.path.as_str())));
        if categories.is_empty() {
            for el in &header_els {
                if let Some(name) = plain(el) {
                    categories.push(CoachCategory {
                        name,
                        rating: None,
                        workload: None,
                    });
                }
            }
        }
        let header_keys: Option<Vec<String>> = header_prefix.as_deref().and_then(|prefix| {
            header_els
                .iter()
                .map(|h| column_key(prefix, &h.path))
                .collect::<Option<Vec<_>>>()
                .filter(|keys| keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k)))
        });
        let named_categories = !categories.is_empty();

        let coach_els: Vec<&Element> = texts
            .iter()
            .filter(|el| is_coach_name_element(el))
            .collect();
        let row_prefixes = row_prefix_for_coaches(&coach_els);
        let coach_names: Vec<String> = coach_els
            .iter()
            .map(|el| plain(el).unwrap_or_default())
            .collect();
        let row_toggles = partition_row_toggles(&coach_names, &row_prefixes, toggles);

        let mut coaches: Vec<CoachRow> = Vec::new();
        for ((coach_el, row_prefix), toggles_of_row) in
            coach_els.iter().zip(row_prefixes.iter()).zip(row_toggles)
        {
            let Some(name) = plain(coach_el) else {
                continue;
            };
            let bound_match = bound_coaches.iter().find(|b| same_player(&b.name, &name));
            let (cells_prefix, row_toggles) = toggles_of_row.unwrap_or_default();
            let cells_prefix = cells_container(&cells_prefix, &row_toggles);
            let in_row = |buttons: &[Element]| -> Vec<Element> {
                let slash = format!("{row_prefix}/");
                buttons
                    .iter()
                    .filter(|b| b.shown && b.path.starts_with(&slash))
                    .cloned()
                    .collect()
            };
            let row_assigns = in_row(assign_buttons);
            let row_unassigns = in_row(unassign_buttons);
            // Per-cell buttons beside the toggles are keyed like them; otherwise by row.
            let cells_slash = format!("{cells_prefix}/");
            let button_prefix = if !row_toggles.is_empty()
                && row_assigns
                    .iter()
                    .chain(&row_unassigns)
                    .all(|b| b.path.starts_with(&cells_slash))
            {
                cells_prefix.as_str()
            } else {
                row_prefix.as_str()
            };

            let columns = if !row_toggles.is_empty() {
                row_columns(
                    &cells_prefix,
                    &row_toggles,
                    header_keys.as_deref(),
                    if named_categories {
                        categories.len()
                    } else {
                        0
                    },
                )
            } else if !row_assigns.is_empty() || !row_unassigns.is_empty() {
                // Per-cell buttons only: their columns, matched like toggles.
                let mut keys: Vec<String> = Vec::new();
                for b in row_assigns.iter().chain(&row_unassigns) {
                    if let Some(key) = column_key(row_prefix, &b.path)
                        && !keys.contains(&key)
                    {
                        keys.push(key);
                    }
                }
                match header_keys.as_deref() {
                    Some(header)
                        if header.len() == categories.len()
                            && keys.iter().all(|k| header.contains(k)) =>
                    {
                        Some(header.to_vec())
                    }
                    _ if keys.len() == categories.len() => Some(keys),
                    _ => None,
                }
            } else {
                None
            };
            let columns = columns.unwrap_or_default();
            if !named_categories {
                while categories.len() < columns.len() {
                    let idx = categories.len();
                    categories.push(CoachCategory {
                        name: format!("Category {idx}"),
                        rating: None,
                        workload: None,
                    });
                }
            }

            let mut cells = Vec::with_capacity(columns.len());
            let mut assigned_categories: Vec<String> = Vec::new();
            for (i, key) in columns.iter().enumerate() {
                let Some(cat_name) = categories.get(i).map(|c| c.name.clone()) else {
                    break;
                };
                let toggle = row_toggles
                    .iter()
                    .copied()
                    .find(|t| column_key(&cells_prefix, &t.path).as_deref() == Some(key));
                let button_in = |buttons: &[Element]| {
                    buttons
                        .iter()
                        .find(|b| column_key(button_prefix, &b.path).as_deref() == Some(key))
                        .cloned()
                };
                let assign_btn = button_in(&row_assigns);
                let unassign_btn = button_in(&row_unassigns);
                let assigned = if let Some(t) = toggle {
                    t.value.as_deref() == Some("true")
                } else if let Some(b) = bound_match {
                    b.assigned_categories
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(&cat_name))
                } else {
                    unassign_btn.as_ref().is_some_and(|b| b.enabled)
                        && assign_btn.as_ref().is_none_or(|b| !b.enabled)
                };
                let enabled = toggle.map(|t| t.enabled).unwrap_or_else(|| {
                    assign_btn.as_ref().is_some_and(|b| b.enabled)
                        || unassign_btn.as_ref().is_some_and(|b| b.enabled)
                });
                if assigned {
                    assigned_categories.push(cat_name.clone());
                }
                cells.push(CoachCell {
                    category_index: i,
                    category: cat_name,
                    assigned,
                    enabled,
                    toggle_path: toggle.map(|t| t.path.clone()),
                    assign_button: assign_btn,
                    unassign_button: unassign_btn,
                });
            }

            if assigned_categories.is_empty()
                && let Some(b) = bound_match
            {
                assigned_categories = b.assigned_categories.clone();
            }

            coaches.push(CoachRow {
                name,
                role: bound_match.and_then(|b| b.role.clone()),
                workload: bound_match.and_then(|b| b.workload.clone()),
                row_path: Some(row_prefix.clone()),
                select_path: Some(coach_el.path.clone()),
                assigned_categories,
                cells,
            });
        }

        // A name shown again outside the table (no cells) is the same coach as its table row.
        let keep: Vec<bool> = coaches
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let first_same = coaches
                    .iter()
                    .position(|other| same_player(&other.name, &row.name))
                    == Some(index);
                let with_cells = coaches.iter().position(|other| {
                    same_player(&other.name, &row.name) && !other.cells.is_empty()
                });
                match with_cells {
                    Some(with) => with == index,
                    None => first_same,
                }
            })
            .collect();
        let mut keep = keep.into_iter();
        coaches.retain(|_| keep.next().unwrap_or(true));

        // Merge any coaches present only in bound records.
        for bound in bound_coaches {
            if !coaches.iter().any(|c| same_player(&c.name, &bound.name)) {
                coaches.push(bound);
            }
        }

        (coaches, categories)
    }

    pub(super) fn resolve_category_index(
        categories: &[CoachCategory],
        target: &CategoryTarget,
    ) -> Option<usize> {
        match target {
            CategoryTarget::Index(idx) => (*idx < categories.len()).then_some(*idx),
            CategoryTarget::Label(raw) => {
                let needle = raw.trim().to_lowercase();
                if let Some(exact) = categories
                    .iter()
                    .position(|c| c.name.trim().to_lowercase() == needle)
                {
                    return Some(exact);
                }
                if let Some(sub) = categories
                    .iter()
                    .position(|c| c.name.trim().to_lowercase().contains(&needle))
                {
                    return Some(sub);
                }
                raw.trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|&idx| idx < categories.len())
            }
        }
    }

    pub(super) fn resolve_coach_index(coaches: &[CoachRow], want: &str) -> Option<usize> {
        let needle = want.trim().to_lowercase();
        if let Some(exact) = coaches
            .iter()
            .position(|c| c.name.trim().to_lowercase() == needle)
        {
            return Some(exact);
        }
        if let Some(same) = coaches.iter().position(|c| same_player(&c.name, want)) {
            return Some(same);
        }
        coaches
            .iter()
            .position(|c| c.name.trim().to_lowercase().contains(&needle))
    }

    fn find_open_coaches_panel_path() -> Result<Option<String>, ToolError> {
        for panel in open_panels()? {
            if panel.to_ascii_lowercase().contains("coach")
                && let Some(el) = find(json!({ "name": panel, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown)
            {
                return Ok(Some(el.path));
            }
        }
        for anchor in COACHES_ANCHORS {
            if let Some(el) = find(json!({ "name": anchor, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown)
            {
                return Ok(Some(el.path));
            }
        }
        Ok(None)
    }

    fn matches_tab_candidates(text: &str, candidates: &[String]) -> bool {
        let norm_text = labels::norm(text);
        candidates.iter().any(|c| labels::norm(c) == norm_text)
            || matches_any(text, &COACHES_TAB_LABELS)
    }

    fn open_coaches_view() -> Result<String, ToolError> {
        if let Some(path) = find_open_coaches_panel_path()? {
            return Ok(path);
        }
        if !panel_open(TRAINING_SCREEN)? {
            bridge::open_tab(Some(TRAINING_SCREEN))?;
            wait_for_panel(COACHES_STEP, TRAINING_SCREEN)?;
            pause();
        }
        if let Some(path) = find_open_coaches_panel_path()? {
            return Ok(path);
        }

        let subtab_hint = bridge::ui_bindings(&[], true)?
            .as_ref()
            .and_then(coaches_subtab_hint);
        let mut candidates: Vec<String> = Vec::new();
        if let Some((_, ref live)) = subtab_hint {
            candidates.push(live.clone());
        }
        for &lbl in &COACHES_TAB_LABELS {
            if !candidates
                .iter()
                .any(|c| labels::norm(c) == labels::norm(lbl))
            {
                candidates.push(lbl.to_owned());
            }
        }

        // Try the secondary navigation bar directly, or folded under "Mais" (`MoreText`).
        if let Some(entry) = ui::nav_entry(&COACHES_TAB_LABELS)? {
            press(&entry)?;
            if let Some(path) = poll_for(MENU_TRIES, find_open_coaches_panel_path)? {
                return Ok(path);
            }
        } else if let Some(more) = ui::more_tab()? {
            press(&more)?;
            if let Some(menu) = poll_for(MENU_TRIES, || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0))
            })? && let Some(item) =
                shown(json!({ "type": "SIText", "under": menu.path, "limit": 40 }))?
                    .into_iter()
                    .find(|el| {
                        plain(el)
                            .as_deref()
                            .is_some_and(|t| matches_tab_candidates(t, &candidates))
                    })
            {
                press(&item)?;
                if let Some(path) = poll_for(MENU_TRIES, find_open_coaches_panel_path)? {
                    return Ok(path);
                }
            }
        }

        // First look for a direct secondary tab on TrainingScreen.
        let direct_tab = shown(json!({ "type": "SIText", "limit": 120 }))?
            .into_iter()
            .find(|el| {
                (el.under(SECONDARY_TABS) || el.under("ButtonOrDropdownSwitch"))
                    && plain(el)
                        .as_deref()
                        .is_some_and(|t| matches_tab_candidates(t, &candidates))
            })
            .or_else(|| {
                shown_labelled(
                    json!({ "type": "SIText", "limit": 20 }),
                    &COACHES_TAB_LABELS,
                )
                .ok()?
                .into_iter()
                .find(|el| el.under(SECONDARY_TABS) || el.under("ButtonOrDropdownSwitch"))
            });

        if let Some(tab) = direct_tab {
            press(&tab)?;
            if let Some(path) = poll_for(MENU_TRIES, find_open_coaches_panel_path)? {
                return Ok(path);
            }
        } else if let Some((Some(parent_label), _)) = subtab_hint {
            // Coaches lives under a parent dropdown tab (e.g. "Treino" -> "Preparadores").
            if let Some(parent_tab) = shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|t| labels::norm(t) == labels::norm(&parent_label))
                })
            {
                press(&parent_tab)?;
                if let Some(menu) = poll_for(MENU_TRIES, || {
                    Ok(find(json!({ "name": MENU, "limit": 3 }))?
                        .into_iter()
                        .find(|el| el.shown && el.children > 0))
                })? && let Some(item) =
                    shown(json!({ "type": "SIText", "under": menu.path, "limit": 40 }))?
                        .into_iter()
                        .find(|el| {
                            plain(el)
                                .as_deref()
                                .is_some_and(|t| matches_tab_candidates(t, &candidates))
                        })
                {
                    press(&item)?;
                    if let Some(path) = poll_for(MENU_TRIES, find_open_coaches_panel_path)? {
                        return Ok(path);
                    }
                }
            }
        }

        if let Some(path) = find_open_coaches_panel_path()? {
            return Ok(path);
        }
        // Coaches may render inline inside TrainingScreen without a separate panel name.
        if let Some(screen) = find(json!({ "name": TRAINING_SCREEN, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown)
        {
            return Ok(screen.path);
        }
        Err(not_confirmed(
            COACHES_STEP,
            "TrainingScreen Coaches view did not open",
        ))
    }

    fn discover_coach_buttons(card: &str) -> Result<CoachButtons, ToolError> {
        let mut buttons = CoachButtons::default();
        if let Some(found) = ui::buttons_by_event(card, EVENT_ASSISTANT_ASSIGN)? {
            buttons.assistant_assign = found;
        }
        if let Some(found) = ui::buttons_by_event(card, EVENT_CLEAR_COACHES)? {
            buttons.clear = found;
        }
        if let Some(found) = ui::buttons_by_event(card, EVENT_ASSIGN_COACH)? {
            buttons.assign = found;
        }
        if let Some(found) = ui::buttons_by_event(card, EVENT_UNASSIGN_COACH)? {
            buttons.unassign = found;
        }
        Ok(buttons)
    }

    fn build_available_actions(buttons: &CoachButtons) -> Result<Vec<Value>, ToolError> {
        let specs: [(&str, &str, &[Element]); 4] = [
            (
                "assistant_assign",
                EVENT_ASSISTANT_ASSIGN,
                &buttons.assistant_assign,
            ),
            ("clear", EVENT_CLEAR_COACHES, &buttons.clear),
            ("assign", EVENT_ASSIGN_COACH, &buttons.assign),
            ("unassign", EVENT_UNASSIGN_COACH, &buttons.unassign),
        ];
        let mut out = Vec::new();
        for (action, event, els) in specs {
            if els.is_empty() {
                continue;
            }
            let lbls = labels(els)?;
            let enabled = els.iter().any(|el| el.enabled);
            let primary = els
                .iter()
                .zip(&lbls)
                .find(|(el, _)| el.enabled)
                .or_else(|| els.iter().zip(&lbls).next());
            if let Some((el, lbl)) = primary {
                out.push(json!({
                    "action": action,
                    "event": event,
                    "enabled": enabled,
                    "count": els.len(),
                    "label": lbl.as_deref().map(strip_markup),
                    "path": el.path,
                }));
            }
        }
        Ok(out)
    }

    /// The table has a row-selection radio as well as a checkbox for each assignment.
    /// Their Rust-side element types may overlap: use the SelectionCell container's
    /// position, not the toggle's reported type or its value.
    pub(super) fn remove_row_selectors(toggles: &mut Vec<Element>, selection_cells: &[Element]) {
        toggles.retain(|el| {
            !el.under("SelectionCell")
                && !selection_cells
                    .iter()
                    .any(|cell| cell.path == el.path || cell.contains(el))
        });
    }

    fn read_coaches_snapshot(card: &str) -> Result<CoachesSnapshot, ToolError> {
        let assignments_rec = bridge::ui_bound_records(Some(COACH_ASSIGNMENT_REF), &[])?;
        let ratings_rec = bridge::ui_bound_records(Some(CATEGORY_RATINGS_REF), &[])?;
        let workloads_rec = bridge::ui_bound_records(Some(CATEGORY_WORKLOADS_REF), &[])?;

        let bound_categories = parse_bound_categories(ratings_rec.as_ref(), workloads_rec.as_ref());
        let bound_coaches = parse_bound_coaches(assignments_rec.as_ref());

        let buttons = discover_coach_buttons(card)?;
        let available_actions = build_available_actions(&buttons)?;

        let texts = shown(json!({ "type": "SIText", "under": card, "limit": 200 }))?;
        let mut toggles = shown(json!({ "type": "Toggle", "under": card, "limit": 200 }))?;
        for extra in shown(json!({ "type": "ExpandedToggle", "under": card, "limit": 200 }))?
            .into_iter()
            .chain(shown(
                json!({ "type": "SICheckBox", "under": card, "limit": 200 }),
            )?)
        {
            if !toggles.iter().any(|seen| seen.path == extra.path) {
                toggles.push(extra);
            }
        }

        let selection_cells =
            shown(json!({ "type": "SelectionCell", "under": card, "limit": 200 }))?;
        remove_row_selectors(&mut toggles, &selection_cells);

        let (coaches, categories) = merge_coaches_and_categories(
            &texts,
            &toggles,
            &buttons.assign,
            &buttons.unassign,
            bound_coaches,
            bound_categories,
        );

        Ok(CoachesSnapshot {
            coaches,
            categories,
            buttons,
            available_actions,
        })
    }

    pub(super) fn run(arguments: &Value) -> ToolResult {
        let action_raw = arguments
            .get("action")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("read");
        let action = CoachAction::parse(action_raw).ok_or_else(|| {
            ToolError::invalid(
                format!("unknown training coaches action {action_raw:?}"),
                "Pass action as read, assistant_assign, clear, assign, or unassign.",
            )
        })?;

        let coach_arg = match arguments.get("coach") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            Some(_) => {
                return Err(ToolError::invalid(
                    "coach must be a non-empty string",
                    "Pass coach as the coach's name from game_training_coaches_manage.",
                ));
            }
        };
        let category_arg = CategoryTarget::parse(arguments.get("category"))?;
        let confirm = arguments
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if matches!(action, CoachAction::Assign | CoachAction::Unassign) {
            if coach_arg.is_none() {
                return Err(ToolError::invalid(
                    format!("coach is required for action {:?}", action.as_str()),
                    "Pass coach as the coach's name and category as the category label or 0-based index.",
                ));
            }
            if category_arg.is_none() {
                return Err(ToolError::invalid(
                    format!("category is required for action {:?}", action.as_str()),
                    "Pass category as the category label or 0-based index.",
                ));
            }
        }

        let card = open_coaches_view()?;
        let snapshot = read_coaches_snapshot(&card)?;

        if action == CoachAction::Read || !confirm {
            let ready = match action {
                CoachAction::Read => true,
                CoachAction::AssistantAssign => {
                    snapshot.buttons.assistant_assign.iter().any(|b| b.enabled)
                }
                CoachAction::Clear => snapshot.buttons.clear.iter().any(|b| b.enabled),
                CoachAction::Assign | CoachAction::Unassign => {
                    let coach_idx = coach_arg
                        .as_deref()
                        .and_then(|c| resolve_coach_index(&snapshot.coaches, c));
                    let cat_idx = category_arg
                        .as_ref()
                        .and_then(|c| resolve_category_index(&snapshot.categories, c));
                    match (coach_idx, cat_idx) {
                        (Some(ci), Some(ki)) => cell_ready(
                            &snapshot.coaches,
                            ci,
                            ki,
                            action == CoachAction::Assign,
                            snapshot.action_buttons(action),
                        ),
                        _ => false,
                    }
                }
            };
            return Ok(json!({
                "action": action.as_str(),
                "confirmed": false,
                "changed": false,
                "ready": ready,
                "coach": coach_arg,
                "category": category_arg.as_ref().map(CategoryTarget::as_json),
                "coaches": snapshot.coaches_json(),
                "categories": snapshot.categories_json(),
                "available_actions": snapshot.available_actions,
            }));
        }

        let before = snapshot.state_json();

        match action {
            CoachAction::Read => unreachable!(),
            CoachAction::AssistantAssign | CoachAction::Clear => {
                let event = action.event_name().unwrap();
                let candidates = if action == CoachAction::AssistantAssign {
                    &snapshot.buttons.assistant_assign
                } else {
                    &snapshot.buttons.clear
                };
                if candidates.is_empty() {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "training coaches action {:?} ({event}) is unavailable on the current coaches view",
                            action.as_str()
                        ),
                        "Check available_actions for controls bound on TrainingScreen's Coaches tab.",
                    )
                    .with_details(json!({ "available_actions": snapshot.available_actions })));
                }
                let Some(btn) = candidates.iter().find(|b| b.enabled) else {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "training coaches action {:?} ({event}) is currently disabled",
                            action.as_str()
                        ),
                        "Ensure coaching assignments are editable and not locked by staff delegation.",
                    )
                    .with_details(json!({ "available_actions": snapshot.available_actions })));
                };
                press(btn)?;
                let (modal_title, modal_message, modal_handled) =
                    crate::game::club::wait_for_modal_and_handle(true)?;
                let (_, after) = read_until(
                    READ_BACK_TRIES,
                    || Ok(read_coaches_snapshot(&card)?.state_json()),
                    |after: &Value| *after != before,
                )?;
                let changed = after != before;
                Ok(json!({
                    "action": action.as_str(),
                    "confirmed": true,
                    "changed": changed,
                    "event": event,
                    "modal": modal_handled.then(|| json!({
                        "title": modal_title,
                        "message": modal_message,
                    })),
                    "before": before,
                    "after": after,
                }))
            }
            CoachAction::Assign | CoachAction::Unassign => {
                let want_coach = coach_arg.as_deref().expect("validated non-empty coach");
                let want_cat = category_arg.as_ref().expect("validated category");
                let coach_names: Vec<&str> =
                    snapshot.coaches.iter().map(|c| c.name.as_str()).collect();
                let Some(coach_idx) = resolve_coach_index(&snapshot.coaches, want_coach) else {
                    return Err(ToolError::new(
                        Code::NotFound,
                        Backend::GameBridge,
                        format!("no coach row matches {want_coach:?}"),
                        "Call game_training_coaches_manage with action=\"read\" to see coach names.",
                    )
                    .with_details(json!({ "coaches": coach_names })));
                };
                let cat_names: Vec<&str> = snapshot
                    .categories
                    .iter()
                    .map(|c| c.name.as_str())
                    .collect();
                let Some(cat_idx) = resolve_category_index(&snapshot.categories, want_cat) else {
                    return Err(ToolError::invalid(
                        format!("no training category matches {}", want_cat.as_json()),
                        "Pass one of the listed category labels or a 0-based index.",
                    )
                    .with_details(json!({ "categories": cat_names })));
                };
                let matched_coach = snapshot.coaches[coach_idx].clone();
                let matched_cat = snapshot.categories[cat_idx].name.clone();
                let event = action.event_name().unwrap();

                let mut pressed_event: Option<&'static str> = None;
                let mut already_in_state = false;

                if let Some(cell) = matched_coach.cells.get(cat_idx) {
                    let row_btn = if action == CoachAction::Assign {
                        cell.assign_button.as_ref()
                    } else {
                        cell.unassign_button.as_ref()
                    };
                    if let Some(btn) = row_btn {
                        if !btn.enabled {
                            return Err(ToolError::new(
                                Code::PreconditionFailed,
                                Backend::GameBridge,
                                format!(
                                    "{} control ({event}) for {} / {} is disabled",
                                    action.as_str(),
                                    matched_coach.name,
                                    matched_cat
                                ),
                                "This coach-category assignment is currently locked.",
                            ));
                        }
                        press(btn)?;
                        pressed_event = Some(event);
                    } else if let Some(ref toggle_path) = cell.toggle_path {
                        if !cell.enabled {
                            return Err(ToolError::new(
                                Code::PreconditionFailed,
                                Backend::GameBridge,
                                format!(
                                    "assignment toggle for {} / {} is disabled",
                                    matched_coach.name, matched_cat
                                ),
                                "Check if coaching assignments are delegated or locked.",
                            ));
                        }
                        let want_assigned = action == CoachAction::Assign;
                        if cell.assigned == want_assigned {
                            already_in_state = true;
                        } else {
                            bridge::ui_press(toggle_path, None, false)?;
                        }
                    } else {
                        return Err(ToolError::new(
                            Code::PreconditionFailed,
                            Backend::GameBridge,
                            format!(
                                "no interactive control found for {} / {}",
                                matched_coach.name, matched_cat
                            ),
                            "Check available_actions for the controls exposed on the coaches view.",
                        )
                        .with_details(json!({ "available_actions": snapshot.available_actions })));
                    }
                } else {
                    // Fallback to a card-level EventFmxAssignCoach / EventFmxUnassignCoach
                    // button, filtered as the preview's `ready` is (`cell_ready`).
                    let card_btns =
                        card_level_buttons(&snapshot.coaches, snapshot.action_buttons(action));
                    if matched_coach.row_path.is_some() && card_btns.is_empty() {
                        return Err(not_confirmed(
                            COACHES_STEP,
                            format!(
                                "the checkboxes of {}'s row could not be matched one to one with the {} training categories; nothing was pressed",
                                matched_coach.name,
                                snapshot.categories.len()
                            ),
                        )
                        .with_details(json!({ "categories": cat_names })));
                    }
                    if card_btns.is_empty() {
                        return Err(ToolError::new(
                            Code::PreconditionFailed,
                            Backend::GameBridge,
                            format!(
                                "no control ({event}) available to {} {} on {}",
                                action.as_str(),
                                matched_coach.name,
                                matched_cat
                            ),
                            "Check available_actions and coaches cells on the coaches view.",
                        )
                        .with_details(json!({ "available_actions": snapshot.available_actions })));
                    }
                    let Some(btn) = card_btns.iter().find(|b| b.enabled) else {
                        return Err(ToolError::new(
                            Code::PreconditionFailed,
                            Backend::GameBridge,
                            format!(
                                "{} control ({event}) is currently disabled",
                                action.as_str()
                            ),
                            "Check if coaching assignments are delegated or locked.",
                        )
                        .with_details(json!({ "available_actions": snapshot.available_actions })));
                    };
                    if let Some(ref select_path) = matched_coach.select_path {
                        bridge::ui_press(select_path, None, false)?;
                        pause();
                    }
                    press(btn)?;
                    pressed_event = Some(event);
                }

                if already_in_state {
                    return Ok(json!({
                        "action": action.as_str(),
                        "confirmed": true,
                        "changed": false,
                        "coach": matched_coach.name,
                        "category": matched_cat,
                        "category_index": cat_idx,
                        "before": before,
                        "after": before,
                    }));
                }

                let (modal_title, modal_message, modal_handled) =
                    crate::game::club::wait_for_modal_and_handle(true)?;
                let want_assigned = action == CoachAction::Assign;
                let target_state = |snap: &CoachesSnapshot| -> Option<bool> {
                    let row = resolve_coach_index(&snap.coaches, &matched_coach.name)
                        .map(|i| &snap.coaches[i])?;
                    match row.cells.get(cat_idx) {
                        Some(cell) => Some(cell.assigned),
                        None => Some(
                            row.assigned_categories
                                .iter()
                                .any(|c| c.eq_ignore_ascii_case(&matched_cat)),
                        ),
                    }
                };
                let (reached, (after, now)) = read_until(
                    READ_BACK_TRIES,
                    || {
                        let snap = read_coaches_snapshot(&card)?;
                        Ok((snap.state_json(), target_state(&snap)))
                    },
                    |(_, now): &(Value, Option<bool>)| *now == Some(want_assigned),
                )?;
                if !reached {
                    return Err(not_confirmed(
                        COACHES_STEP,
                        format!(
                            "pressed {} for {} / {} but the read-back shows it {}",
                            action.as_str(),
                            matched_coach.name,
                            matched_cat,
                            match now {
                                Some(true) => "assigned",
                                Some(false) => "unassigned",
                                None => "missing",
                            }
                        ),
                    )
                    .with_details(json!({ "before": before, "after": after })));
                }
                let changed = after != before;
                Ok(json!({
                    "action": action.as_str(),
                    "confirmed": true,
                    "changed": changed,
                    "coach": matched_coach.name,
                    "category": matched_cat,
                    "category_index": cat_idx,
                    "event": pressed_event,
                    "modal": modal_handled.then(|| json!({
                        "title": modal_title,
                        "message": modal_message,
                    })),
                    "before": before,
                    "after": after,
                }))
            }
        }
    }
}

/// The `game_training_coaches_manage` tool: inspect or manage coach training assignments on
/// `TrainingScreen`'s Coaches view (`read`, `assistant_assign`, `clear`, `assign`, `unassign`).
#[allow(dead_code)] // Wired into tools/mod.rs in the follow-up integration commit.
pub fn training_coaches_manage(arguments: &Value) -> ToolResult {
    coaches_manage::run(arguments)
}

#[allow(dead_code)] // Wired into tools/mod.rs in the follow-up integration commit.
mod player_training {
    use super::*;
    use crate::game::labels;
    use crate::game::recruitment::open_own_player;
    use crate::game::ui::{self, matches_any};

    const PLAYER_REPORT: &str = "PlayerReport";
    const QUICK_CHAT_CARD: &str = "QuickChatDynamicCard";
    const QUICK_CHAT_EXIT: &str = "ExitButtonsVisible";
    const CHILD_DROPDOWN: &str = "ChildDropdown";
    const QUICK_CHAT_ROUNDS: usize = 12;

    /// Actions supported by `game_player_training_manage`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum PlayerTrainingAction {
        Read,
        NewPosition,
        NewTrait,
        AskStaffTrait,
        Footedness,
        Rest,
        CancelRest,
        CoachingCourse,
    }

    impl PlayerTrainingAction {
        pub(super) fn parse(text: &str) -> Option<Self> {
            match text.trim().to_ascii_lowercase().as_str() {
                "read" => Some(Self::Read),
                "new_position" => Some(Self::NewPosition),
                "new_trait" => Some(Self::NewTrait),
                "ask_staff_trait" => Some(Self::AskStaffTrait),
                "footedness" => Some(Self::Footedness),
                "rest" => Some(Self::Rest),
                "cancel_rest" => Some(Self::CancelRest),
                "coaching_course" => Some(Self::CoachingCourse),
                _ => None,
            }
        }

        pub(super) fn as_str(self) -> &'static str {
            match self {
                Self::Read => "read",
                Self::NewPosition => "new_position",
                Self::NewTrait => "new_trait",
                Self::AskStaffTrait => "ask_staff_trait",
                Self::Footedness => "footedness",
                Self::Rest => "rest",
                Self::CancelRest => "cancel_rest",
                Self::CoachingCourse => "coaching_course",
            }
        }
    }

    #[derive(Debug)]
    pub(super) struct ActionSpec {
        pub(super) action: PlayerTrainingAction,
        pub(super) key: &'static str,
        pub(super) action_ids: &'static [&'static str],
        pub(super) fallback_labels: &'static [&'static str],
    }

    pub(super) const ACTION_SPECS: [ActionSpec; 7] = [
        ActionSpec {
            action: PlayerTrainingAction::NewPosition,
            key: "new_position",
            action_ids: &["PersonTrainingNewPosition"],
            fallback_labels: &[
                "Nova Posição",
                "Treinar Nova Posição",
                "New Position",
                "Train New Position",
            ],
        },
        ActionSpec {
            action: PlayerTrainingAction::NewTrait,
            key: "new_trait",
            action_ids: &["PersonTrainingNewPreferredMove"],
            fallback_labels: &[
                "Novo Movimento Preferido",
                "Treinar Traço",
                "New Trait",
                "Discuss New Trait",
                "Train New Trait",
            ],
        },
        ActionSpec {
            action: PlayerTrainingAction::AskStaffTrait,
            key: "ask_staff_trait",
            action_ids: &["PlayerAskStaffToSuggestPlayerTraitTraining"],
            fallback_labels: &["Pedir sugestão de traço", "Ask Staff To Suggest Trait"],
        },
        ActionSpec {
            action: PlayerTrainingAction::Footedness,
            key: "footedness",
            action_ids: &["PlayerFootednessTraitTraining"],
            fallback_labels: &["Pé Mais Fraco", "Weaker Foot"],
        },
        ActionSpec {
            action: PlayerTrainingAction::Rest,
            key: "rest",
            action_ids: &["PersonRestTrainingSchedule", "PersonTrainingIntensityRest"],
            fallback_labels: &["Descansar", "Rest"],
        },
        ActionSpec {
            action: PlayerTrainingAction::CancelRest,
            key: "cancel_rest",
            action_ids: &["PersonCancelRestTrainingSchedule"],
            fallback_labels: &["Cancelar Descanso", "Cancel Rest"],
        },
        ActionSpec {
            action: PlayerTrainingAction::CoachingCourse,
            key: "coaching_course",
            action_ids: &["PersonCoachingCourse"],
            fallback_labels: &["Enviar para Curso de Treinador", "Send on Coaching Course"],
        },
    ];

    #[derive(Clone, Debug)]
    struct ResolvedSpec {
        spec: &'static ActionSpec,
        resolved_action_id: &'static str,
        live_labels: Vec<String>,
    }

    #[derive(Clone, Debug)]
    struct SubmenuOption {
        label: String,
        category: Option<String>,
        enabled: bool,
    }

    #[derive(Clone, Debug)]
    struct DiscoveredAction {
        action: PlayerTrainingAction,
        key: &'static str,
        action_id: &'static str,
        label: String,
        enabled: bool,
        owner_tab: Element,
        parent_dd: Option<Element>,
        entry_el: Element,
        child_dd: Option<Element>,
        submenu_depth: usize,
        submenu_options: Vec<SubmenuOption>,
    }

    impl DiscoveredAction {
        fn option_labels(&self) -> Vec<String> {
            self.submenu_options
                .iter()
                .map(|o| match &o.category {
                    Some(cat) => format!("{cat} / {}", o.label),
                    None => o.label.clone(),
                })
                .collect()
        }

        fn to_json(&self) -> Value {
            let options: Vec<Value> = self
                .submenu_options
                .iter()
                .enumerate()
                .map(|(index, opt)| {
                    json!({
                        "index": index,
                        "label": opt.label,
                        "category": opt.category,
                        "enabled": opt.enabled,
                    })
                })
                .collect();
            json!({
                "action": self.key,
                "action_id": self.action_id,
                "label": self.label,
                "enabled": self.enabled,
                "has_submenu": self.child_dd.is_some(),
                "options": options,
            })
        }
    }

    /// Resolve a spec's live display labels via `ui::subtab_action_label(action_id)?` first,
    /// ahead of its bilingual fallback labels.
    pub(super) fn resolve_spec_live_labels(
        spec: &'static ActionSpec,
    ) -> Result<(Option<&'static str>, Vec<String>), ToolError> {
        let mut matched_id = None;
        let mut live = Vec::new();
        for &action_id in spec.action_ids {
            if let Some(label) = ui::subtab_action_label(action_id)? {
                let trimmed = label.trim();
                if !trimmed.is_empty() {
                    if matched_id.is_none() {
                        matched_id = Some(action_id);
                    }
                    if !live
                        .iter()
                        .any(|seen: &String| labels::norm(seen) == labels::norm(trimmed))
                    {
                        live.push(trimmed.to_owned());
                    }
                }
            }
        }
        Ok((matched_id, live))
    }

    /// Whether a menu row's `label` matches one of the live resolved labels (when present) or
    /// falls back to the spec's bilingual fallback labels.
    pub(super) fn entry_matches_action(
        label: &str,
        live_labels: &[String],
        fallback_labels: &[&str],
    ) -> bool {
        let norm_lbl = labels::norm(label);
        if !live_labels.is_empty() {
            return live_labels
                .iter()
                .any(|live| labels::norm(live) == norm_lbl);
        }
        let lower = label.trim().to_lowercase();
        matches_any(label, fallback_labels)
            || fallback_labels.iter().any(|f| {
                let fl = f.to_lowercase();
                lower == fl || lower.contains(&fl)
            })
    }

    /// Match a `choice` (0-based integer index, numeric string, exact label, or substring) against
    /// submenu options (supporting both flat labels and `"Category / Label"`).
    pub(super) fn resolve_choice_index(
        options: &[(Option<String>, String)],
        choice: &Value,
    ) -> Option<usize> {
        if let Some(idx) = choice.as_u64() {
            let idx = idx as usize;
            return (idx < options.len()).then_some(idx);
        }
        let raw = choice.as_str()?.trim();
        if raw.is_empty() {
            return None;
        }
        let lower = raw.to_lowercase();
        if let Some(exact) = options.iter().position(|(cat, lbl)| {
            lbl.trim().to_lowercase() == lower
                || cat
                    .as_deref()
                    .is_some_and(|c| format!("{c} / {lbl}").to_lowercase() == lower)
        }) {
            return Some(exact);
        }
        if let Some(sub) = options.iter().position(|(cat, lbl)| {
            lbl.trim().to_lowercase().contains(&lower)
                || cat
                    .as_deref()
                    .is_some_and(|c| format!("{c} / {lbl}").to_lowercase().contains(&lower))
        }) {
            return Some(sub);
        }
        raw.parse::<usize>().ok().filter(|&idx| idx < options.len())
    }

    fn subtab_parent_hints(specs: &[ResolvedSpec]) -> Result<Vec<String>, ToolError> {
        let Some(reply) = bridge::ui_bindings(&[], true)? else {
            return Ok(Vec::new());
        };
        let mut parents = Vec::new();
        let Some(arr) = reply.get("subtabs").and_then(Value::as_array) else {
            return Ok(parents);
        };
        for entry in arr {
            if entry.get("is_valid").and_then(Value::as_bool) != Some(true) {
                continue;
            }
            let Some(action) = entry.get("action").and_then(Value::as_str) else {
                continue;
            };
            let wanted = specs.iter().any(|rs| {
                rs.spec
                    .action_ids
                    .iter()
                    .any(|id| id.eq_ignore_ascii_case(action))
            });
            if wanted
                && let Some(parent) = entry
                    .get("parent")
                    .and_then(Value::as_str)
                    .map(strip_markup)
                    .filter(|s| !s.is_empty())
                && !parents
                    .iter()
                    .any(|seen: &String| seen.eq_ignore_ascii_case(&parent))
            {
                parents.push(parent);
            }
        }
        Ok(parents)
    }

    fn dropdown_rows_under(
        menu_child_path: &str,
    ) -> Result<Vec<(String, Element, Option<Element>)>, ToolError> {
        let rows = find(json!({ "type": "DropdownRow", "under": menu_child_path, "limit": 60 }))?;
        let mut out = Vec::new();
        for row in rows {
            if !row.shown {
                continue;
            }
            let label = shown(json!({ "type": "SIText", "under": row.path, "limit": 10 }))?
                .into_iter()
                .find(|t| t.name.as_deref() != Some("TooltipLabel") && plain(t).is_some());
            let Some(mut label_el) = label else {
                continue;
            };
            let Some(text) = plain(&label_el) else {
                continue;
            };
            // Reflect disabled state from either the row or the label text.
            label_el.enabled &= row.enabled;
            let child_dd = find(json!({
                "name": CHILD_DROPDOWN,
                "under": row.path,
                "limit": 3,
            }))?
            .into_iter()
            .find(|el| el.shown);
            out.push((text, label_el, child_dd));
        }
        Ok(out)
    }

    fn close_floating_menu(tab_to_toggle: Option<&Element>) -> Result<(), ToolError> {
        let is_open = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .any(|el| el.shown && el.children > 0);
        if is_open && let Some(tab) = tab_to_toggle {
            let _ = press(tab);
            pause();
        }
        Ok(())
    }

    fn open_player_tab_menu(tab: &Element) -> Result<Option<Element>, ToolError> {
        let was_open = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .any(|el| el.shown && el.children > 0);
        if was_open {
            press(tab)?;
            if let Some(m) = poll_for(2, || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0))
            })? {
                return Ok(Some(m));
            }
        }
        press(tab)?;
        poll_for(MENU_TRIES, || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })
    }

    fn open_child_submenu(
        child_dd: &Element,
        min_children: usize,
    ) -> Result<Option<String>, ToolError> {
        let before: Option<Vec<String>> = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children >= min_children)
            .map(|m| format!("{}/{}", m.path, m.children - 1))
            .map(|p| {
                dropdown_rows_under(&p).map(|rows| rows.into_iter().map(|(l, _, _)| l).collect())
            })
            .transpose()?;
        match bridge::ui_hover(&child_dd.path, None) {
            Ok(_) => {}
            Err(err)
                if err.code == Code::BackendError
                    && err.message.contains("unknown op 'ui_hover'") =>
            {
                press(child_dd)?;
            }
            Err(_) => return Ok(None),
        }
        poll_for(MENU_TRIES, || {
            let Some(sub_path) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children >= min_children)
                .map(|m| format!("{}/{}", m.path, m.children - 1))
            else {
                return Ok(None);
            };
            if let Some(ref prev) = before {
                let now: Vec<String> = dropdown_rows_under(&sub_path)?
                    .into_iter()
                    .map(|(l, _, _)| l)
                    .collect();
                if now.is_empty() || now == *prev {
                    return Ok(None);
                }
            }
            Ok(Some(sub_path))
        })
    }

    fn ordered_player_report_tabs(
        preferred_parents: &[String],
    ) -> Result<Vec<(String, Element)>, ToolError> {
        const PRIORITY_LABELS: &[&str] = &[
            "Desenvolvimento",
            "Development",
            "Treino",
            "Training",
            "Dados Pessoais",
            "Personal Details",
        ];
        let tabs_root = shown(json!({ "name": SECONDARY_TABS, "limit": 5 }))?
            .into_iter()
            .next();
        let tabs: Vec<(String, Element)> = if let Some(root) = tabs_root {
            shown(json!({ "type": "SIText", "under": root.path, "limit": 80 }))?
                .into_iter()
                .filter_map(|el| plain(&el).map(|t| (t, el)))
                .collect()
        } else {
            shown(json!({ "type": "SIText", "limit": 200 }))?
                .into_iter()
                .filter(|el| el.under(SECONDARY_TABS))
                .filter_map(|el| plain(&el).map(|t| (t, el)))
                .collect()
        };
        let mut ranked: Vec<(u8, String, Element)> = tabs
            .into_iter()
            .map(|(label, el)| {
                let rank = if preferred_parents
                    .iter()
                    .any(|p| labels::norm(p) == labels::norm(&label))
                {
                    0
                } else if PRIORITY_LABELS
                    .iter()
                    .any(|p| label.trim().eq_ignore_ascii_case(p))
                    || matches_any(&label, PRIORITY_LABELS)
                {
                    1
                } else {
                    2
                };
                (rank, label, el)
            })
            .collect();
        ranked.sort_by_key(|(rank, _, _)| *rank);
        Ok(ranked.into_iter().map(|(_, lbl, el)| (lbl, el)).collect())
    }

    /// Read options from a matched action's `ChildDropdown` (supporting one nested category level
    /// such as `Train New Trait -> Category -> Specific Trait`).
    fn read_submenu_options(
        child_dd: &Element,
        depth: usize,
    ) -> Result<Vec<SubmenuOption>, ToolError> {
        let Some(sub_path) = open_child_submenu(child_dd, depth)? else {
            return Ok(Vec::new());
        };
        let rows = dropdown_rows_under(&sub_path)?;
        let mut options = Vec::new();
        for (lbl, el, nested_dd) in rows {
            if let Some(nested) = nested_dd
                && let Some(nested_path) = open_child_submenu(&nested, depth + 1)?
            {
                let nested_rows = dropdown_rows_under(&nested_path)?;
                if !nested_rows.is_empty() {
                    for (leaf_lbl, leaf_el, _) in nested_rows {
                        options.push(SubmenuOption {
                            label: leaf_lbl,
                            category: Some(lbl.clone()),
                            enabled: el.enabled && leaf_el.enabled,
                        });
                    }
                    continue;
                }
            }
            options.push(SubmenuOption {
                label: lbl,
                category: None,
                enabled: el.enabled,
            });
        }
        Ok(options)
    }

    struct QuickChatState {
        body_language: Option<String>,
        bubbles: Vec<String>,
        choices: Vec<(String, Element)>,
        exit_btn: Option<Element>,
    }

    fn read_quick_chat_state(card_path: &str) -> Result<QuickChatState, ToolError> {
        let texts = shown(json!({ "type": "SIText", "under": card_path, "limit": 150 }))?;
        let mut body_language: Option<String> = None;
        let mut bubbles: Vec<String> = Vec::new();
        let mut choices: Vec<(String, Element)> = Vec::new();
        let mut exit_btn: Option<Element> = None;

        for el in texts {
            let Some(text) = plain(&el) else {
                continue;
            };
            if el.under("BodyLanguage") && el.name.as_deref() == Some("text") {
                body_language = Some(text);
            } else if el.under("SpeakToMeetingAnswerActionButton")
                && el.name.as_deref() == Some("text")
            {
                choices.push((text, el));
            } else if el.under(QUICK_CHAT_EXIT)
                && el.under("StandardButton")
                && el.name.as_deref() == Some("text")
            {
                exit_btn = Some(el);
            } else if (el.under("NPCBubbleFrame")
                || (el.under("unity-content-container")
                    && !el.under("SubActions")
                    && el.name.as_deref() == Some("text")
                    && el.path.contains("/1/1/0/0/0/0/")))
                && !bubbles.contains(&text)
            {
                bubbles.push(text);
            }
        }
        Ok(QuickChatState {
            body_language,
            bubbles,
            choices,
            exit_btn,
        })
    }

    fn handle_training_quick_chat(
        preferred_choice: Option<&Value>,
    ) -> Result<Option<Value>, ToolError> {
        if !panel_opens(QUICK_CHAT_CARD, MODAL_TRIES)? {
            return Ok(None);
        }
        let Some(card_path) = find(json!({ "name": QUICK_CHAT_CARD, "limit": 3 }))?
            .into_iter()
            .next()
            .map(|el| el.path)
        else {
            return Ok(None);
        };
        let mut transcript: Vec<Value> = Vec::new();
        let mut closed = false;
        let mut pending_choice = preferred_choice;

        for _ in 0..QUICK_CHAT_ROUNDS {
            let QuickChatState {
                body_language,
                bubbles,
                choices,
                exit_btn,
            } = read_quick_chat_state(&card_path)?;
            if choices.is_empty() {
                if let Some(exit_el) = exit_btn {
                    press(&exit_el)?;
                    closed = panel_closes(QUICK_CHAT_CARD, MODAL_TRIES)?;
                } else {
                    closed = !panel_open(QUICK_CHAT_CARD)?;
                }
                transcript.push(json!({
                    "body_language": body_language,
                    "bubbles": bubbles,
                    "ended": true,
                }));
                break;
            }
            let pick_idx = if let Some(choice) = pending_choice.take() {
                let pairs: Vec<(Option<String>, String)> =
                    choices.iter().map(|(l, _)| (None, l.clone())).collect();
                resolve_choice_index(&pairs, choice).unwrap_or(0)
            } else {
                0
            };
            let (choice_text, choice_el) = &choices[pick_idx];
            transcript.push(json!({
                "body_language": body_language,
                "bubbles": bubbles,
                "spoke": choice_text,
            }));
            press(choice_el)?;
            pause();
            if !panel_open(QUICK_CHAT_CARD)? {
                closed = true;
                break;
            }
        }
        Ok(Some(json!({
            "closed": closed,
            "transcript": transcript,
        })))
    }

    pub(super) fn run(arguments: &Value) -> ToolResult {
        let player = arguments
            .get("player")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ToolError::invalid(
                    "player is required",
                    "Pass the squad player's name (for example from save_squad_list).",
                )
            })?;
        let action_raw = arguments
            .get("action")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("read");
        let action = PlayerTrainingAction::parse(action_raw).ok_or_else(|| {
            ToolError::invalid(
                format!("unknown player training action {action_raw:?}"),
                "Pass action as read, new_position, new_trait, ask_staff_trait, footedness, rest, cancel_rest, or coaching_course.",
            )
        })?;
        let choice_arg = match arguments.get("choice") {
            None | Some(Value::Null) => None,
            Some(Value::Number(n)) if n.as_u64().is_some() => Some(Value::Number(n.clone())),
            Some(Value::String(s)) if !s.trim().is_empty() => {
                Some(Value::String(s.trim().to_owned()))
            }
            Some(_) => {
                return Err(ToolError::invalid(
                    "choice must be a non-empty string or 0-based integer index",
                    "Omit choice to inspect submenu options first.",
                ));
            }
        };
        let confirm = arguments
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let matched_player = open_own_player(player)?;

        // Resolve each action's live label via ui::subtab_action_label(action_id)? first.
        let mut resolved_specs: Vec<ResolvedSpec> = Vec::with_capacity(ACTION_SPECS.len());
        for spec in &ACTION_SPECS {
            let (matched_id, live_labels) = resolve_spec_live_labels(spec)?;
            resolved_specs.push(ResolvedSpec {
                spec,
                resolved_action_id: matched_id.unwrap_or(spec.action_ids[0]),
                live_labels,
            });
        }
        let preferred_parents = subtab_parent_hints(&resolved_specs)?;
        let tabs = ordered_player_report_tabs(&preferred_parents)?;

        let mut discovered: Vec<DiscoveredAction> = Vec::new();
        for (_, tab_el) in &tabs {
            let Some(menu) = open_player_tab_menu(tab_el)? else {
                continue;
            };
            let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
            for (lbl, el, child_dd) in &top_rows {
                for rs in &resolved_specs {
                    if discovered.iter().any(|d| d.action == rs.spec.action) {
                        continue;
                    }
                    if entry_matches_action(lbl, &rs.live_labels, rs.spec.fallback_labels) {
                        let should_inspect_sub =
                            action == PlayerTrainingAction::Read || action == rs.spec.action;
                        let submenu_options = if should_inspect_sub && let Some(dd) = child_dd {
                            read_submenu_options(dd, 2)?
                        } else {
                            Vec::new()
                        };
                        discovered.push(DiscoveredAction {
                            action: rs.spec.action,
                            key: rs.spec.key,
                            action_id: rs.resolved_action_id,
                            label: lbl.clone(),
                            enabled: el.enabled,
                            owner_tab: tab_el.clone(),
                            parent_dd: None,
                            entry_el: el.clone(),
                            child_dd: child_dd.clone(),
                            submenu_depth: 2,
                            submenu_options,
                        });
                    }
                }
            }

            // Also scan 1-level ChildDropdown submenus (e.g. Desenvolvimento -> Treino -> ...).
            for (_, _, maybe_dd) in &top_rows {
                let Some(dd) = maybe_dd else {
                    continue;
                };
                if discovered
                    .iter()
                    .any(|d| d.child_dd.as_ref().is_some_and(|c| c.path == dd.path))
                {
                    continue;
                }
                let Some(sub_path) = open_child_submenu(dd, 2)? else {
                    continue;
                };
                let sub_rows = dropdown_rows_under(&sub_path)?;
                for (lbl, el, child_dd) in sub_rows {
                    for rs in &resolved_specs {
                        if discovered.iter().any(|d| d.action == rs.spec.action) {
                            continue;
                        }
                        if entry_matches_action(&lbl, &rs.live_labels, rs.spec.fallback_labels) {
                            let should_inspect_sub =
                                action == PlayerTrainingAction::Read || action == rs.spec.action;
                            let submenu_options =
                                if should_inspect_sub && let Some(ref nested_dd) = child_dd {
                                    read_submenu_options(nested_dd, 3)?
                                } else {
                                    Vec::new()
                                };
                            discovered.push(DiscoveredAction {
                                action: rs.spec.action,
                                key: rs.spec.key,
                                action_id: rs.resolved_action_id,
                                label: lbl.clone(),
                                enabled: el.enabled,
                                owner_tab: tab_el.clone(),
                                parent_dd: Some(dd.clone()),
                                entry_el: el.clone(),
                                child_dd: child_dd.clone(),
                                submenu_depth: 3,
                                submenu_options,
                            });
                        }
                    }
                }
            }
            close_floating_menu(Some(tab_el))?;

            if action != PlayerTrainingAction::Read && discovered.iter().any(|d| d.action == action)
            {
                break;
            }
            if discovered.len() == ACTION_SPECS.len() {
                break;
            }
        }

        let available_actions: Vec<Value> =
            discovered.iter().map(DiscoveredAction::to_json).collect();

        if action == PlayerTrainingAction::Read || !confirm {
            let target = discovered.iter().find(|d| d.action == action);
            let mut selected_preview: Option<String> = None;
            let mut options_out: Vec<String> = Vec::new();
            if let Some(t) = target {
                options_out = t.option_labels();
                if let Some(ref choice) = choice_arg
                    && !t.submenu_options.is_empty()
                {
                    let pairs: Vec<(Option<String>, String)> = t
                        .submenu_options
                        .iter()
                        .map(|o| (o.category.clone(), o.label.clone()))
                        .collect();
                    let Some(idx) = resolve_choice_index(&pairs, choice) else {
                        return Err(ToolError::invalid(
                            format!("no submenu option matching {choice} for {:?}", t.label),
                            format!("Available options: {}", options_out.join(", ")),
                        )
                        .with_details(json!({ "options": options_out })));
                    };
                    selected_preview = Some(options_out[idx].clone());
                }
            }
            return Ok(json!({
                "player": matched_player,
                "action": action.as_str(),
                "confirmed": false,
                "changed": false,
                "available": action == PlayerTrainingAction::Read || target.is_some(),
                "enabled": target.map(|t| t.enabled),
                "action_id": target.map(|t| t.action_id),
                "entry": target.map(|t| t.label.clone()),
                "options": options_out,
                "selected_preview": selected_preview,
                "available_actions": available_actions,
            }));
        }

        let Some(target) = discovered.iter().find(|d| d.action == action) else {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "player training action {:?} is unavailable for {matched_player}",
                    action.as_str()
                ),
                "Call game_player_training_manage with action=\"read\" to inspect available training actions for this player.",
            )
            .with_details(json!({ "available_actions": available_actions })));
        };
        if !target.enabled {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "{:?} ({}) is currently disabled for {matched_player}",
                    target.label, target.action_id
                ),
                "The game does not currently allow this training action for this player.",
            )
            .with_details(json!({ "available_actions": available_actions })));
        }

        // Reopen the owner tab menu fresh so element paths are current before pressing.
        let menu = open_player_tab_menu(&target.owner_tab)?.ok_or_else(|| {
            not_confirmed(
                PLAYER_REPORT,
                format!("menu did not reopen for {:?}", target.label),
            )
        })?;
        let entry_rows = if let Some(ref p_dd) = target.parent_dd {
            let sub = open_child_submenu(p_dd, 2)?
                .ok_or_else(|| not_confirmed(PLAYER_REPORT, "parent submenu did not reopen"))?;
            dropdown_rows_under(&sub)?
        } else {
            dropdown_rows_under(&format!("{}/0", menu.path))?
        };
        let (_, fresh_entry, fresh_child_dd) = entry_rows
            .into_iter()
            .find(|(lbl, _, _)| lbl.eq_ignore_ascii_case(&target.label))
            .unwrap_or_else(|| {
                (
                    target.label.clone(),
                    target.entry_el.clone(),
                    target.child_dd.clone(),
                )
            });

        let mut executed_choice: Option<String> = None;
        let mut choice_used_in_submenu = false;

        if let Some(ref dd) = fresh_child_dd {
            let Some(sub_path) = open_child_submenu(dd, target.submenu_depth)? else {
                close_floating_menu(Some(&target.owner_tab))?;
                return Err(not_confirmed(
                    PLAYER_REPORT,
                    format!("submenu for {:?} did not open", target.label),
                ));
            };
            let sub_rows = dropdown_rows_under(&sub_path)?;
            // Flatten 1-level or 2-level submenu options with fresh elements.
            let mut fresh_options: Vec<(Option<String>, String, Option<Element>, Element)> =
                Vec::new();
            for (lbl, el, nested_dd) in sub_rows {
                if let Some(nested) = nested_dd
                    && let Some(nested_path) =
                        open_child_submenu(&nested, target.submenu_depth + 1)?
                {
                    let nested_rows = dropdown_rows_under(&nested_path)?;
                    if !nested_rows.is_empty() {
                        for (leaf_lbl, mut leaf_el, _) in nested_rows {
                            leaf_el.enabled &= el.enabled;
                            fresh_options.push((
                                Some(lbl.clone()),
                                leaf_lbl,
                                Some(nested.clone()),
                                leaf_el,
                            ));
                        }
                        continue;
                    }
                }
                fresh_options.push((None, lbl, None, el));
            }
            let offered: Vec<String> = fresh_options
                .iter()
                .map(|(cat, lbl, _, _)| match cat {
                    Some(c) => format!("{c} / {lbl}"),
                    None => lbl.clone(),
                })
                .collect();
            let Some(ref choice) = choice_arg else {
                close_floating_menu(Some(&target.owner_tab))?;
                return Err(ToolError::invalid(
                    format!(
                        "{:?} requires choosing one of its submenu options",
                        target.label
                    ),
                    format!("Pass choice as one of: {}", offered.join(", ")),
                )
                .with_details(json!({ "options": offered })));
            };
            let pairs: Vec<(Option<String>, String)> = fresh_options
                .iter()
                .map(|(cat, lbl, _, _)| (cat.clone(), lbl.clone()))
                .collect();
            let Some(idx) = resolve_choice_index(&pairs, choice) else {
                close_floating_menu(Some(&target.owner_tab))?;
                return Err(ToolError::invalid(
                    format!("no submenu option matching {choice} for {:?}", target.label),
                    format!("Available options: {}", offered.join(", ")),
                )
                .with_details(json!({ "options": offered })));
            };
            let (cat, leaf_lbl, nested_parent, opt_el) = &fresh_options[idx];
            if !opt_el.enabled {
                close_floating_menu(Some(&target.owner_tab))?;
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    format!(
                        "option {:?} under {:?} is disabled for {matched_player}",
                        offered[idx], target.label
                    ),
                    "Pick an enabled option from the submenu.",
                )
                .with_details(json!({ "options": offered })));
            }
            let el_to_press = if let Some(nested_dd) = nested_parent {
                // Reopen the matched nested category submenu so its leaf path is active.
                if let Some(nested_path) = open_child_submenu(nested_dd, target.submenu_depth + 1)?
                {
                    dropdown_rows_under(&nested_path)?
                        .into_iter()
                        .find(|(l, _, _)| l.eq_ignore_ascii_case(leaf_lbl))
                        .map(|(_, e, _)| e)
                        .unwrap_or_else(|| opt_el.clone())
                } else {
                    opt_el.clone()
                }
            } else {
                opt_el.clone()
            };
            press(&el_to_press)?;
            executed_choice = Some(match cat {
                Some(c) => format!("{c} / {leaf_lbl}"),
                None => leaf_lbl.clone(),
            });
            choice_used_in_submenu = true;
        } else {
            press(&fresh_entry)?;
        }

        let (dialog_title, dialog_message, dialog_confirmed) =
            crate::game::club::wait_for_modal_and_handle(true)?;
        let quick_chat_choice = if choice_used_in_submenu {
            None
        } else {
            choice_arg.as_ref()
        };
        let quick_chat = handle_training_quick_chat(quick_chat_choice)?;

        Ok(json!({
            "player": matched_player,
            "action": action.as_str(),
            "action_id": target.action_id,
            "entry": target.label,
            "choice": executed_choice,
            "confirmed": true,
            "changed": true,
            "dialog_title": dialog_title,
            "dialog_message": dialog_message,
            "dialog_confirmed": dialog_confirmed,
            "quick_chat": quick_chat,
        }))
    }
}

/// The `game_player_training_manage` tool: inspect or trigger individual player training /
/// development actions on `PlayerReport` (`read`, `new_position`, `new_trait`, `ask_staff_trait`,
/// `footedness`, `rest`, `cancel_rest`, `coaching_course`).
#[allow(dead_code)] // Wired into tools/mod.rs in the follow-up integration commit.
pub fn player_training_manage(arguments: &Value) -> ToolResult {
    player_training::run(arguments)
}

#[cfg(test)]
mod tests {
    mod bug_history;

    use super::*;

    fn element(
        path: &str,
        name: Option<&str>,
        text: &str,
        value: Option<&str>,
        ancestors: &[&str],
    ) -> Element {
        Element {
            path: path.to_owned(),
            name: name.map(str::to_owned),
            text: Some(text.to_owned()),
            value: value.map(str::to_owned),
            enabled: true,
            shown: true,
            children: 0,
            ancestors: ancestors.iter().map(|a| (*a).to_owned()).collect(),
            classes: Vec::new(),
        }
    }

    #[test]
    fn a_mentoring_row_pairs_its_cell_toggle_and_name() {
        let table = "0/6/0/2/1/0/0/3/0/2/0/0";
        let cells: Vec<Element> = (0..3)
            .map(|row| element(&format!("{table}/{row}/0"), None, "", None, &["View"]))
            .collect();
        let toggles: Vec<Element> = (0..3)
            .map(|row| {
                let on = if row == 1 { "true" } else { "false" };
                element(
                    &format!("{table}/{row}/0/0/0"),
                    None,
                    "",
                    Some(on),
                    &["View"],
                )
            })
            .collect();
        let names: Vec<Element> = ["Zé Lucas", "Anatolii Trubin", "Tomás Araújo"]
            .iter()
            .enumerate()
            .map(|(row, name)| {
                element(
                    &format!("{table}/{row}/1/0/0/0/1/0"),
                    Some("primary-text"),
                    &format!("<link=\"0\">{name}</link>"),
                    None,
                    &["player-name-button-template", "BindingExpect"],
                )
            })
            .collect();
        let rows = mentoring_rows(&cells, &toggles, &names);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].name, "Tomás Araújo");
        assert_eq!(rows[2].cell, format!("{table}/2/0"));
        assert_eq!(selected_names(&rows), vec!["Anatolii Trubin".to_owned()]);
        assert!(same_members(
            &selected_names(&rows),
            &["Anatolii Trubin".to_owned()]
        ));
        assert!(!same_members(
            &selected_names(&rows),
            &["Anatolii Trubin".to_owned(), "Zé Lucas".to_owned()]
        ));
    }

    /// A calendar grid laid out as the game's: week `w`, day column `c`, header under
    /// `G/w/1/c/0` and session slot `s` under `G/w/1/c/1/0/s`.
    fn grid(numbers: &[u32], events: &[(usize, u32)]) -> (Vec<Vec<Element>>, Vec<Element>) {
        let mut weeks = Vec::new();
        let mut buttons = Vec::new();
        for (w, week) in numbers.chunks(7).enumerate() {
            let mut headers = Vec::new();
            for (c, number) in week.iter().enumerate() {
                let text = if *number == 1 {
                    "1 Dec".to_owned()
                } else {
                    number.to_string()
                };
                headers.push(element(
                    &format!("G/{w}/1/{c}/0/0"),
                    None,
                    &text,
                    None,
                    &["Header"],
                ));
                for s in 0..3 {
                    if !events.contains(&(w * 7 + c, s + 1)) {
                        buttons.push(element(
                            &format!("G/{w}/1/{c}/1/0/{s}/b"),
                            None,
                            "",
                            None,
                            &[],
                        ));
                    }
                }
            }
            weeks.push(headers);
        }
        (weeks, buttons)
    }

    fn december_2029() -> Vec<u32> {
        (26..=30).chain(1..=31).chain(1..=6).collect()
    }

    #[test]
    fn the_calendar_reads_dates_by_their_weekday_and_length() {
        assert_eq!(day_number("1 Dec"), Some(1));
        assert_eq!(day_number(" 27 "), Some(27));
        assert_eq!(day_number("Dec"), None);
        assert_eq!(label_year("December 2029"), Some(2029));
        assert_eq!(label_year("Dezembro de 2029"), Some(2029));
        // Live: the calendar's first column was Monday 26 November 2029.
        assert_eq!(weekday(2029, 11, 26), 0);
        assert_eq!(weekday(2029, 12, 1), 5);
        assert_eq!(weekday(2030, 1, 1), 1);
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(days_in_month(2029, 2), 28);
    }

    #[test]
    fn a_calendar_grid_tells_its_month_and_its_slots() {
        let (weeks, buttons) = grid(&december_2029(), &[(15, 1)]);
        let days = calendar_days(&weeks, &buttons);
        assert_eq!(days.len(), 42);
        assert_eq!(month_shown(&days, 2029), Some(12));
        assert_eq!(month_shown(&days, 2030), None);

        let tenth = month_day(&days, (2029, 12), 10).unwrap();
        assert_eq!(tenth.column, 0);
        let slots: Vec<(u32, &str)> = tenth
            .slots
            .iter()
            .map(|(n, b)| (*n, b.path.as_str()))
            .collect();
        assert_eq!(
            slots,
            [
                (1, "G/2/1/0/1/0/0/b"),
                (2, "G/2/1/0/1/0/1/b"),
                (3, "G/2/1/0/1/0/2/b")
            ]
        );
        // The 11th's first slot holds a match: its other slots keep their numbers.
        let eleventh: Vec<u32> = month_day(&days, (2029, 12), 11)
            .unwrap()
            .slots
            .iter()
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(eleventh, [2, 3]);
        // The month's own days, not November's 26th to 30th before it.
        assert_eq!(month_day(&days, (2029, 12), 28).unwrap().column, 4);
        assert_eq!(
            month_day(&days, (2029, 12), 28).unwrap().header,
            "G/4/1/4/0/0"
        );
    }

    #[test]
    fn the_session_card_groups_its_slots_under_their_days() {
        // Paths from TrainingSessionSelectCard, live 2026-12-04: day columns part at segment
        // 24, slots at segment 36; the 15th's second slot held an event.
        let card = "0/8/0/0/0/2/0/0/0/1/0/0/0/0/0/0/0/0/0/0/1/0/0/0";
        let headers: Vec<Element> = (0..7)
            .map(|c| {
                element(
                    &format!("{card}/{c}/0/0/0/0/0/0/0/0/0/0"),
                    None,
                    &(10 + c).to_string(),
                    None,
                    &["Header"],
                )
            })
            .collect();
        let tail = "0/0/0/0/0/0/0/0/0/0/0/0/0/0/0/0/0/0/0/0/0/0";
        let buttons: Vec<Element> = (0..7)
            .flat_map(|c| {
                let slots: &[u32] = if c == 5 { &[0, 2] } else { &[0, 1, 2] };
                slots.iter().map(move |s| {
                    element(
                        &format!("{card}/{c}/0/0/0/0/0/0/1/1/0/0/0/{s}/{tail}"),
                        None,
                        "",
                        None,
                        &[],
                    )
                })
            })
            .collect::<Vec<_>>();
        let days = calendar_days(&[headers], &buttons);
        let slots = |number: u32| -> Vec<(u32, String)> {
            days.iter()
                .find(|day| day.number == Some(number))
                .unwrap()
                .slots
                .iter()
                .map(|(n, b)| (*n, b.path.clone()))
                .collect()
        };
        assert_eq!(
            slots(13),
            [
                (1, format!("{card}/3/0/0/0/0/0/0/1/1/0/0/0/0/{tail}")),
                (2, format!("{card}/3/0/0/0/0/0/0/1/1/0/0/0/1/{tail}")),
                (3, format!("{card}/3/0/0/0/0/0/0/1/1/0/0/0/2/{tail}")),
            ]
        );
        let fifteenth: Vec<u32> = slots(15).into_iter().map(|(n, _)| n).collect();
        assert_eq!(fifteenth, [1, 3]);
    }

    #[test]
    fn a_month_opening_on_monday_may_have_a_twin() {
        // January and October 2029 both open on a Monday and have 31 days.
        let numbers: Vec<u32> = (1..=31).chain(1..=4).collect();
        let (weeks, buttons) = grid(&numbers, &[]);
        let days = calendar_days(&weeks, &buttons);
        assert_eq!(month_candidates(&days, 2029), [1, 10]);
        assert_eq!(month_shown(&days, 2029), None);
        // The label names the month the days cannot tell apart.
        assert_eq!(
            calendar_month(Some("Outubro de 2029"), &days),
            Some((2029, 10))
        );
        assert_eq!(calendar_month(Some("January 2029"), &days), Some((2029, 1)));
    }

    #[test]
    fn a_label_naming_another_month_is_not_overruled_by_the_grid() {
        // January 2029's grid: its days fit January and October alike.
        let numbers: Vec<u32> = (1..=31).chain(1..=4).collect();
        let (weeks, buttons) = grid(&numbers, &[]);
        let days = calendar_days(&weeks, &buttons);
        // Twin month: the label says January, so October is not shown, whatever the days fit.
        assert!(calendar_shows(Some("January 2029"), &days, (2029, 1)));
        assert!(!calendar_shows(Some("January 2029"), &days, (2029, 10)));
        assert!(calendar_shows(Some("Outubro de 2029"), &days, (2029, 10)));
        // A label without a month name leaves it to the days.
        assert!(calendar_shows(Some("2029"), &days, (2029, 10)));
        assert!(!calendar_shows(Some("2028"), &days, (2029, 10)));

        // Stale grid: the label already reads March, the days are still July 2026's. The days
        // alone would say July; the month is unknown until the grid catches up.
        let july: Vec<u32> = (29..=30).chain(1..=31).chain(1..=9).collect();
        let (weeks, buttons) = grid(&july, &[]);
        let days = calendar_days(&weeks, &buttons);
        assert_eq!(month_shown(&days, 2026), Some(7));
        assert_eq!(calendar_month(Some("Março de 2026"), &days), None);
        assert!(!calendar_shows(Some("Março de 2026"), &days, (2026, 7)));
        assert!(!calendar_shows(Some("Março de 2026"), &days, (2026, 3)));
        // No month name: the days decide.
        assert_eq!(calendar_month(Some("2026"), &days), Some((2026, 7)));
    }

    #[test]
    fn calendar_labels_name_their_month_in_the_client_language() {
        assert_eq!(label_month("Julho de 2026"), Some(7));
        assert_eq!(label_month("July 2026"), Some(7));
        assert_eq!(label_month("Março de 2027"), Some(3));
        assert_eq!(label_month("Fevereiro de 2027"), Some(2));
        assert_eq!(label_month("Dezembro de 2029"), Some(12));
        assert_eq!(label_month("December 2029"), Some(12));
        assert_eq!(label_month("Sep 2026"), Some(9));
        assert_eq!(label_month("juillet 2026"), Some(7));
        assert_eq!(label_month("Août 2026"), Some(8));
        assert_eq!(label_month("2026"), None);
        assert_eq!(label_month("Temporada de 2026"), None);
    }

    #[test]
    fn a_calendar_missing_its_leading_weeks_still_shows_its_month() {
        // Live 2026-12-09 (Portuguese client, career started in July 2026): "Julho de 2026"
        // with no week built before Monday 13 July, so the grid's only 1st is August's.
        let numbers: Vec<u32> = (13..=31).chain(1..=2).collect();
        let (weeks, buttons) = grid(&numbers, &[]);
        let days = calendar_days(&weeks, &buttons);
        assert_eq!(days.len(), 21);
        assert_eq!(month_shown(&days, 2026), Some(7));
        assert_eq!(
            calendar_month(Some("Julho de 2026"), &days),
            Some((2026, 7))
        );
        let fifteenth = month_day(&days, (2026, 7), 15).unwrap();
        assert_eq!(fifteenth.column, 2);
        assert_eq!(fifteenth.header, "G/0/1/2/0/0");
        // August's 1st and 2nd are not July's.
        assert!(month_day(&days, (2026, 7), 1).is_none());
        assert_eq!(
            month_day(&days, (2026, 7), 31).unwrap().header,
            "G/2/1/4/0/0"
        );
        // The week of a target date is the week its own day sits in.
        let week = schedule_manage::select_week_days(&days, Some((2026, 7, 22)));
        assert_eq!(week.first().and_then(|d| d.number), Some(20));
    }

    #[test]
    fn a_full_calendar_grid_still_reads_its_month_with_runs() {
        // July 2026: Monday 29 June to Sunday 9 August.
        let numbers: Vec<u32> = (29..=30).chain(1..=31).chain(1..=9).collect();
        let (weeks, buttons) = grid(&numbers, &[]);
        let days = calendar_days(&weeks, &buttons);
        assert_eq!(month_shown(&days, 2026), Some(7));
        assert_eq!(
            calendar_month(Some("Julho de 2026"), &days),
            Some((2026, 7))
        );
        assert_eq!(month_day(&days, (2026, 7), 1).unwrap().column, 2);
        assert_eq!(
            month_day(&days, (2026, 7), 30).unwrap().header,
            "G/4/1/3/0/0"
        );
    }

    #[test]
    fn training_schedule_set_checks_its_date_arguments_before_the_game() {
        let code = |args: Value| training_schedule_set(&args).unwrap_err().code;
        assert_eq!(code(json!({"date": "2029-13-01"})), Code::InvalidArgument);
        assert_eq!(code(json!({"date": "10/12/2029"})), Code::InvalidArgument);
        assert_eq!(
            code(json!({"date": "2029-12-10", "slot": 4})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"date": "2029-12-10", "slot": 0})),
            Code::InvalidArgument
        );
        assert_eq!(code(json!({"slot": 2})), Code::InvalidArgument);
        assert_eq!(
            code(json!({"date": "2029-12-10", "slot_index": 1})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"date": "2029-12-10", "take_control": "always"})),
            Code::InvalidArgument
        );
        assert_eq!(TakeControl::parse("once"), Some(TakeControl::Once));
        assert_eq!(
            TakeControl::parse("all").map(TakeControl::frame),
            Some("si-visible-secondary")
        );
    }

    #[test]
    fn mentoring_group_set_checks_its_arguments_before_the_game() {
        let code = |args: Value| mentoring_group_set(&args).unwrap_err().code;
        assert_eq!(
            code(json!({"players": ["Zé Lucas"]})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"group": "Mentoring Group 1"})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"group": "Mentoring Group 1", "players": []})),
            Code::InvalidArgument
        );
    }

    #[test]
    fn training_intensity_set_validates_arguments_before_the_game() {
        let missing_int = training_intensity_set(&json!({"index": 0})).unwrap_err();
        assert_eq!(missing_int.code, Code::InvalidArgument);

        let missing_band = training_intensity_set(&json!({"intensity": "Normal"})).unwrap_err();
        assert_eq!(missing_band.code, Code::InvalidArgument);
    }

    #[test]
    fn individual_training_set_validates_field_and_arguments() {
        assert_eq!(individual_field_index("in_possession_role").unwrap(), 0);
        assert_eq!(individual_field_index("out_of_possession_role").unwrap(), 1);
        assert_eq!(individual_field_index("additional_focus").unwrap(), 2);
        assert_eq!(individual_field_index("intensity").unwrap(), 3);
        assert_eq!(
            individual_field_index("unknown").unwrap_err().code,
            Code::InvalidArgument
        );

        let missing_val = individual_training_set(&json!({"player": "Artur"})).unwrap_err();
        assert_eq!(missing_val.code, Code::InvalidArgument);
    }

    #[test]
    fn summary_tab_is_found_by_tab_list_anchor_in_any_language() {
        let detailed = element(
            "0/6/1/0",
            Some("navigation-tab-title-text"),
            "Details",
            None,
            &[
                "navigation-tab-default-default",
                "TabDetailed",
                DETAILED_VIEW_TABS,
            ],
        );
        let summary = element(
            "0/6/2/0",
            Some("navigation-tab-title-text"),
            "Übersicht",
            None,
            &[
                "navigation-tab-default-default",
                SUMMARY_TAB_ANCHOR,
                DETAILED_VIEW_TABS,
            ],
        );
        let tabs = [detailed.clone(), summary.clone()];
        let hit = find_summary_tab(&tabs).unwrap();
        assert_eq!(hit.path, "0/6/2/0");

        // Disabled, hidden or outside DetailedViewTabs are skipped.
        let mut disabled = summary.clone();
        disabled.enabled = false;
        assert!(find_summary_tab(&[detailed.clone(), disabled]).is_none());

        let mut hidden = summary;
        hidden.shown = false;
        assert!(find_summary_tab(&[detailed, hidden]).is_none());

        let stray = element(
            "0/6/3/0",
            Some("navigation-tab-title-text"),
            "Übersicht",
            None,
            &["navigation-tab-default-default", SUMMARY_TAB_ANCHOR],
        );
        assert!(find_summary_tab(&[stray]).is_none());
    }

    #[test]
    fn mentoring_locators_ignore_count_frame_and_match_by_structure() {
        let texts = vec![
            element(
                "0/6/0/0",
                Some("text"),
                "Mentoring-Gruppe 1",
                None,
                &["unity-radio-button-group__container", GROUPS_LIST],
            ),
            element(
                "0/6/0/1",
                Some("text"),
                "3/3",
                None,
                &[
                    COUNT_FRAME,
                    "unity-radio-button-group__container",
                    GROUPS_LIST,
                ],
            ),
            element(
                "0/6/0/2",
                Some("label"),
                "Neue Mentoring-Gruppe erstellen",
                None,
                &[CREATE_GROUP_BUTTON, "button", MENTORING_GROUPS_BLOCK],
            ),
            element(
                "0/6/0/3",
                None,
                "Co-Trainer bitten, Mentoring-Gruppen zuzuweisen",
                None,
                &[
                    "GenericActionButtonDataWidget",
                    "SimpleButton",
                    ASK_ASSISTANT_ANCHOR,
                ],
            ),
            element(
                "0/6/0/4",
                Some("text"),
                "Du hast derzeit keine Mentoring-Gruppen",
                None,
                &["hasGroupsSwitch", MENTORING_GROUPS_BLOCK],
            ),
        ];
        let groups: Vec<String> = mentoring_group_elements(&texts)
            .into_iter()
            .filter_map(plain)
            .collect();
        assert_eq!(groups, ["Mentoring-Gruppe 1"]);
        assert_eq!(
            mentoring_action_labels(&texts),
            [
                "Neue Mentoring-Gruppe erstellen",
                "Co-Trainer bitten, Mentoring-Gruppen zuzuweisen",
            ]
        );

        let mut create_by_name = element(
            "0/6/0/create",
            Some(CREATE_GROUP_BUTTON),
            "",
            None,
            &["button", MENTORING_GROUPS_BLOCK],
        );
        let mut create_by_class = element(
            "0/6/0/create-cls",
            None,
            "",
            None,
            &["button", MENTORING_GROUPS_BLOCK],
        );
        create_by_class.classes = vec![CREATE_GROUP_CLASS.to_owned()];
        let mut ask_btn = element(
            "0/6/0/ask",
            None,
            "",
            None,
            &["SimpleButton", ASK_ASSISTANT_ANCHOR, MENTORING_GROUPS_BLOCK],
        );

        assert_eq!(
            find_create_group_button(&[ask_btn.clone(), create_by_name.clone()])
                .unwrap()
                .path,
            "0/6/0/create"
        );
        assert_eq!(
            find_create_group_button(&[ask_btn.clone(), create_by_class])
                .unwrap()
                .path,
            "0/6/0/create-cls"
        );
        assert_eq!(
            find_ask_assistant_button(&[create_by_name.clone(), ask_btn.clone()])
                .unwrap()
                .path,
            "0/6/0/ask"
        );

        // When the group editor is open, both sidebar buttons are disabled and skipped.
        create_by_name.enabled = false;
        ask_btn.enabled = false;
        assert!(find_create_group_button(&[create_by_name]).is_none());
        assert!(find_ask_assistant_button(&[ask_btn]).is_none());
    }

    #[test]
    fn open_training_card_falls_back_to_translated_secondary_tab_on_older_bridge() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        crate::game::labels::testing::set(&[]);
        crate::game::labels::testing::translate("orientar", "Mentoring-DE");

        let card_open = Arc::new(AtomicBool::new(false));
        let card_open_srv = card_open.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            match req["op"].as_str().unwrap() {
                "game_state" => {
                    let panels = if card_open_srv.load(Ordering::SeqCst) {
                        json!([TRAINING_SCREEN, MENTORING_CARD])
                    } else {
                        json!([TRAINING_SCREEN])
                    };
                    json!({"id": id, "ok": true, "result": {"phase": "in_game", "open_panels": panels}})
                        .to_string()
                }
                "open_tab" => json!({"id": id, "ok": true, "result": {"opened": true}}).to_string(),
                "open_bound_secondary_tab" => {
                    assert_eq!(req["panel"], json!(MENTORING_CARD));
                    json!({
                        "id": id,
                        "ok": false,
                        "error": "NotSupportedException: unknown op 'open_bound_secondary_tab'"
                    })
                    .to_string()
                }
                "ui_find" => {
                    let matches = if req["name"].as_str() == Some(MENTORING_CARD) {
                        json!([{
                            "path": "0/6/0", "name": MENTORING_CARD, "type": "Panel",
                            "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                        }])
                    } else if req["text"].as_str() == Some("mentoring-de") {
                        json!([{
                            "path": "0/3/tab-mentor", "name": null, "type": "SIText",
                            "text": "Mentoring-DE", "shown": true, "enabled": true,
                            "children": 0, "ancestors": ["ButtonOrDropdownSwitch", SECONDARY_TABS],
                            "classes": []
                        }])
                    } else {
                        json!([])
                    };
                    json!({"id": id, "ok": true, "result": {"matches": matches}}).to_string()
                }
                "ui_press" => {
                    assert_eq!(req["path"], json!("0/3/tab-mentor"));
                    card_open_srv.store(true, Ordering::SeqCst);
                    json!({"id": id, "ok": true, "result": {"pressed": true}}).to_string()
                }
                other => panic!("unexpected op {other}"),
            }
        });
        let _env = BridgeEnv::set(server.addr());
        let path = open_training_card(MENTORING_CARD, MENTORING_TAB).unwrap();
        assert_eq!(path, "0/6/0");
        crate::game::labels::testing::set(&[]);
    }

    #[test]
    fn mentoring_manage_creates_reads_and_asks_assistant_by_structure() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU8, Ordering};

        // 0 = no groups, 1 = group created, 2 = assistant assigned second group.
        let stage = Arc::new(AtomicU8::new(0));
        let stage_srv = stage.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let st = stage_srv.load(Ordering::SeqCst);
            let result = match req["op"].as_str().unwrap() {
                "game_state" => json!({
                    "phase": "in_game",
                    "open_panels": [TRAINING_SCREEN, MENTORING_CARD]
                }),
                "ui_find" => {
                    let matches = if req["name"].as_str() == Some(MENTORING_CARD) {
                        json!([{
                            "path": "0/6/0", "name": MENTORING_CARD, "type": "Panel",
                            "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                        }])
                    } else if req["type"].as_str() == Some("SIButton") {
                        json!([
                            {
                                "path": "0/6/0/create", "name": CREATE_GROUP_BUTTON,
                                "type": "SIButton", "text": "", "shown": true, "enabled": true,
                                "children": 1, "ancestors": ["button", MENTORING_GROUPS_BLOCK],
                                "classes": ["sibutton", CREATE_GROUP_CLASS]
                            },
                            {
                                "path": "0/6/0/ask", "name": null,
                                "type": "SIButton", "text": "", "shown": true, "enabled": true,
                                "children": 1, "ancestors": ["SimpleButton", ASK_ASSISTANT_ANCHOR, MENTORING_GROUPS_BLOCK],
                                "classes": ["sibutton"]
                            }
                        ])
                    } else if req["under"].as_str() == Some("0/6/0/ask") {
                        json!([{
                            "path": "0/6/0/ask/label", "name": null, "type": "SIText",
                            "text": "Co-Trainer bitten", "shown": true, "enabled": true,
                            "children": 0, "ancestors": ["SimpleButton", ASK_ASSISTANT_ANCHOR],
                            "classes": []
                        }])
                    } else {
                        let mut texts = vec![
                            json!({
                                "path": "0/6/0/create/lbl", "name": "label", "type": "SIText",
                                "text": "Neue Gruppe", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [CREATE_GROUP_BUTTON, "button", MENTORING_GROUPS_BLOCK],
                                "classes": []
                            }),
                            json!({
                                "path": "0/6/0/ask/label", "name": null, "type": "SIText",
                                "text": "Co-Trainer bitten", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["SimpleButton", ASK_ASSISTANT_ANCHOR],
                                "classes": []
                            }),
                        ];
                        if st == 0 {
                            texts.push(json!({
                                "path": "0/6/0/empty", "name": null, "type": "SIText",
                                "text": "Keine Mentoring-Gruppen", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["hasGroupsSwitch", MENTORING_GROUPS_BLOCK],
                                "classes": []
                            }));
                        } else {
                            // Put CountFrame BEFORE the group name to prove it is filtered out.
                            texts.push(json!({
                                "path": "0/6/0/g1/count", "name": "text", "type": "SIText",
                                "text": "0/3", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [COUNT_FRAME, GROUPS_LIST],
                                "classes": []
                            }));
                            texts.push(json!({
                                "path": "0/6/0/g1/name", "name": "text", "type": "SIText",
                                "text": "Gruppe 1", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["unity-radio-button-group__container", GROUPS_LIST],
                                "classes": []
                            }));
                        }
                        if st >= 2 {
                            texts.push(json!({
                                "path": "0/6/0/g2/count", "name": "text", "type": "SIText",
                                "text": "3/3", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [COUNT_FRAME, GROUPS_LIST],
                                "classes": []
                            }));
                            texts.push(json!({
                                "path": "0/6/0/g2/name", "name": "text", "type": "SIText",
                                "text": "Gruppe 2", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["unity-radio-button-group__container", GROUPS_LIST],
                                "classes": []
                            }));
                        }
                        Value::Array(texts)
                    };
                    json!({"matches": matches})
                }
                "ui_press" => {
                    match req["path"].as_str().unwrap() {
                        "0/6/0/create" => stage_srv.store(1, Ordering::SeqCst),
                        "0/6/0/ask" => stage_srv.store(2, Ordering::SeqCst),
                        other => panic!("unexpected press {other}"),
                    }
                    json!({"pressed": true})
                }
                other => panic!("unexpected op {other}"),
            };
            json!({"id": id, "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Empty state in German: has_groups is false without any string-matching notice.
        let empty = mentoring_manage(&json!({})).unwrap();
        assert_eq!(empty["has_groups"], json!(false));
        assert_eq!(
            empty["actions"],
            json!(["Neue Gruppe", "Co-Trainer bitten"])
        );

        // 2. Create empty group presses button-base-trailing-icon-label and ignores CountFrame.
        let created = mentoring_manage(&json!({"create_empty_group": true})).unwrap();
        assert_eq!(created["created"], json!(true));
        assert_eq!(created["group"], json!("Gruppe 1"));

        // 3. Read with 1 group: has_groups is true.
        let with_one = mentoring_manage(&json!({})).unwrap();
        assert_eq!(with_one["has_groups"], json!(true));

        // 4. Ask assistant presses ask-assistant-to-assign and reports its button label.
        let asked = mentoring_manage(&json!({"ask_assistant": true})).unwrap();
        assert_eq!(asked["asked_assistant"], json!("Co-Trainer bitten"));
        assert_eq!(asked["has_groups"], json!(true));
    }

    #[test]
    fn open_individual_summary_presses_tab_list_not_tab_detailed() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let on_summary = Arc::new(AtomicBool::new(false));
        let on_summary_srv = on_summary.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let result = match req["op"].as_str().unwrap() {
                "game_state" => json!({
                    "phase": "in_game",
                    "open_panels": [TRAINING_SCREEN, INDIVIDUAL_TOOL]
                }),
                "ui_find" => {
                    let matches = if req["name"].as_str() == Some(INDIVIDUAL_TOOL) {
                        json!([{
                            "path": "0/6/0", "name": INDIVIDUAL_TOOL, "type": "Panel",
                            "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                        }])
                    } else if req["name"].as_str() == Some("navigation-tab-title-text") {
                        json!([
                            {
                                "path": "0/6/0/1/0", "name": "navigation-tab-title-text",
                                "type": "SIText", "text": "Details", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["navigation-tab-default-default", "TabDetailed", DETAILED_VIEW_TABS],
                                "classes": []
                            },
                            {
                                "path": "0/6/0/2/0", "name": "navigation-tab-title-text",
                                "type": "SIText", "text": "Übersicht", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["navigation-tab-default-default", SUMMARY_TAB_ANCHOR, DETAILED_VIEW_TABS],
                                "classes": []
                            }
                        ])
                    } else if req["type"].as_str() == Some("SIDropdown") {
                        if on_summary_srv.load(Ordering::SeqCst) {
                            json!([{
                                "path": "0/6/0/scroll/row0/dd0", "name": null, "type": "SIDropdown",
                                "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                            }])
                        } else {
                            json!([])
                        }
                    } else if req["type"].as_str() == Some("SIScrollView") {
                        json!([{
                            "path": "0/6/0/scroll", "name": null, "type": "SIScrollView",
                            "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                        }])
                    } else {
                        json!([])
                    };
                    json!({"matches": matches})
                }
                "ui_press" => {
                    assert_eq!(req["path"], json!("0/6/0/2/0"));
                    on_summary_srv.store(true, Ordering::SeqCst);
                    json!({"pressed": true})
                }
                other => panic!("unexpected op {other}"),
            };
            json!({"id": id, "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let (card, scroll) = open_individual_summary().unwrap();
        assert_eq!(card, "0/6/0");
        assert_eq!(scroll, "0/6/0/scroll");
    }

    #[test]
    fn training_schedule_set_listing_closes_session_card() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };

        let card_open = Arc::new(AtomicBool::new(false));
        let card_open_srv = card_open.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec![TRAINING_SCREEN];
                    if card_open_srv.load(Ordering::SeqCst) {
                        panels.push(SESSION_SELECT_CARD);
                    }
                    json!({ "phase": "in_game", "open_panels": panels })
                }
                "ui_find" => {
                    let matches = if req["name"].as_str() == Some(TRAINING_CALENDAR) {
                        json!([{
                            "path": "0/cal", "name": TRAINING_CALENDAR, "type": "VisualElement",
                            "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                        }])
                    } else if req["name"].as_str() == Some(SESSION_SELECT_CARD) {
                        json!([{
                            "path": "0/card", "name": SESSION_SELECT_CARD, "type": "Panel",
                            "shown": true, "enabled": true, "children": 2, "ancestors": [], "classes": []
                        }])
                    } else if req["type"].as_str() == Some("SIButton")
                        && req["under"].as_str() == Some("0/cal")
                    {
                        json!([{
                            "path": "0/cal/slot0", "name": null, "type": "SIButton",
                            "shown": true, "enabled": true, "children": 1,
                            "ancestors": [SESSION_ITEM_ANCHOR], "classes": []
                        }])
                    } else if req["type"].as_str() == Some("SIButton")
                        && req["under"].as_str() == Some("0/card")
                    {
                        json!([
                            {
                                "path": "0/card/close", "name": null, "type": "SIButton",
                                "shown": true, "enabled": true, "children": 0,
                                "ancestors": ["close-button"], "classes": []
                            },
                            {
                                "path": "0/card/slot0", "name": null, "type": "SIButton",
                                "shown": true, "enabled": true, "children": 1,
                                "ancestors": [SESSION_ITEM_ANCHOR], "classes": []
                            }
                        ])
                    } else if req["name"].as_str() == Some("Name")
                        && req["under"].as_str() == Some("0/card/slot0")
                    {
                        json!([{
                            "path": "0/card/slot0/t", "name": "Name", "type": "SIText",
                            "text": "General - Overall", "shown": true, "enabled": true,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if req["type"].as_str() == Some("SIText")
                        && req["under"].as_str() == Some("0/card")
                    {
                        json!([{
                            "path": "0/card/opt0", "name": null, "type": "SIText",
                            "text": "Overall", "shown": true, "enabled": true,
                            "children": 0, "ancestors": ["unity-radio-button-group__container"], "classes": []
                        }])
                    } else {
                        json!([])
                    };
                    json!({ "matches": matches })
                }
                "ui_press" => {
                    match req["path"].as_str() {
                        Some("0/cal/slot0") => card_open_srv.store(true, Ordering::SeqCst),
                        Some("0/card/close") => card_open_srv.store(false, Ordering::SeqCst),
                        other => panic!("unexpected press {other:?}"),
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id, "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = training_schedule_set(&json!({})).unwrap();
        assert_eq!(reply["confirmed"], json!(false));
        assert_eq!(reply["editable_slots_count"], json!(1));
        assert_eq!(reply["slots"][0]["session"], json!("General - Overall"));
        assert_eq!(reply["visible_sessions"], json!(["Overall"]));
        assert!(
            !card_open.load(Ordering::SeqCst),
            "TrainingSessionSelectCard must be closed before listing returns"
        );
    }

    #[test]
    fn merge_mentoring_rows_deduplicates_and_preserves_order_and_selected_state() {
        let row = |name: &str, cell: &str, selected: bool| MentoringRow {
            name: name.to_owned(),
            cell: cell.to_owned(),
            selected,
        };
        let mut merged = Vec::new();
        merge_mentoring_rows(
            &mut merged,
            vec![
                row("Anatolii Trubin", "0/t/0/0", true),
                row("António Silva", "0/t/1/0", false),
                row("João Neves", "0/t/2/0", false),
            ],
        );
        // Second overlapping page repeats António Silva (case-insensitively) and João Neves
        // (selected observed on the overlap), adds André Silva (distinct surname-mate) and
        // Tomás Araújo.
        merge_mentoring_rows(
            &mut merged,
            vec![
                row("antónio silva", "0/t/0/0", false),
                row("João Neves", "0/t/1/0", true),
                row("André Silva", "0/t/2/0", false),
                row("Tomás Araújo", "0/t/3/0", true),
            ],
        );
        // Third overlapping page repeats Anatolii Trubin with selected=false; true stays true.
        merge_mentoring_rows(
            &mut merged,
            vec![
                row("Anatolii Trubin", "0/t/0/0", false),
                row("Zé Lucas", "0/t/1/0", false),
            ],
        );

        let summary: Vec<(&str, bool)> = merged
            .iter()
            .map(|r| (r.name.as_str(), r.selected))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("Anatolii Trubin", true),
                ("António Silva", false),
                ("João Neves", true),
                ("André Silva", false),
                ("Tomás Araújo", true),
                ("Zé Lucas", false),
            ]
        );
    }

    #[test]
    fn mentoring_group_set_scrolls_virtualised_table_for_players_below_the_fold() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::{Arc, Mutex};

        struct State {
            editor_open: bool,
            scroll: f64,
            // Virtualised table: 4 players; offset < 200 binds [0, 1], offset >= 200 binds [1, 2, 3].
            selected: [bool; 4],
            saved: [bool; 4],
        }

        let names = [
            "Anatolii Trubin",
            "António Silva",
            "João Neves",
            "Tomás Araújo",
        ];
        let state = Arc::new(Mutex::new(State {
            editor_open: false,
            scroll: 0.0,
            selected: [true, false, true, false],
            saved: [true, false, true, false],
        }));
        let state_srv = state.clone();

        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let mut st = state_srv.lock().unwrap();
            let visible = |scroll: f64| -> &'static [usize] {
                if scroll < 200.0 { &[0, 1] } else { &[1, 2, 3] }
            };
            let result = match req["op"].as_str().unwrap() {
                "game_state" => json!({
                    "phase": "in_game",
                    "open_panels": [TRAINING_SCREEN, MENTORING_CARD]
                }),
                "ui_find" => {
                    let matches = if req["name"].as_str() == Some(MENTORING_CARD) {
                        json!([{
                            "path": "0/card", "name": MENTORING_CARD, "type": "Panel",
                            "shown": true, "enabled": true, "children": 2, "ancestors": [], "classes": []
                        }])
                    } else if req["type"].as_str() == Some("SIText") {
                        json!([{
                            "path": "0/card/g1", "name": "text", "type": "SIText",
                            "text": "Group 1", "shown": true, "enabled": true,
                            "children": 0, "ancestors": [GROUPS_LIST], "classes": []
                        }])
                    } else if req["name"].as_str() == Some("group_name") {
                        json!([{
                            "path": "0/card/hdr/group_name", "name": "group_name", "type": "SIText",
                            "text": "Group 1", "shown": true, "enabled": true,
                            "children": 0, "ancestors": ["frame-mentoring-group"], "classes": []
                        }])
                    } else if req["type"].as_str() == Some("SIButton") {
                        let mut btns = vec![json!({
                            "path": "0/card/edit", "name": null, "type": "SIButton",
                            "shown": true, "enabled": true, "children": 0,
                            "ancestors": ["EditButton", "frame-mentoring-group"], "classes": []
                        })];
                        if st.editor_open {
                            btns.push(json!({
                                "path": "0/card/confirm", "name": null, "type": "SIButton",
                                "shown": true, "enabled": true, "children": 0,
                                "ancestors": ["ConfirmButton", "bottom_panel"], "classes": []
                            }));
                            btns.push(json!({
                                "path": "0/card/cancel", "name": null, "type": "SIButton",
                                "shown": true, "enabled": true, "children": 0,
                                "ancestors": ["cancel_button", "bottom_panel"], "classes": []
                            }));
                        }
                        Value::Array(btns)
                    } else if req["type"].as_str() == Some("SIScrollView") {
                        if st.editor_open {
                            json!([
                                {
                                    "path": "0/card/outer-scroll", "name": null, "type": "SIScrollView",
                                    "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                                },
                                {
                                    "path": "0/card/outer-scroll/table-scroll", "name": null, "type": "SIScrollView",
                                    "shown": true, "enabled": true, "children": 3, "ancestors": [], "classes": []
                                }
                            ])
                        } else {
                            json!([])
                        }
                    } else if req["type"].as_str() == Some("SelectionCell") && st.editor_open {
                        Value::Array(
                            visible(st.scroll)
                                .iter()
                                .enumerate()
                                .map(|(slot, _)| json!({
                                    "path": format!("0/card/outer-scroll/table-scroll/row{slot}/0"),
                                    "name": null, "type": "SelectionCell",
                                    "shown": true, "enabled": true, "children": 1,
                                    "ancestors": [], "classes": []
                                }))
                                .collect(),
                        )
                    } else if req["type"].as_str() == Some("Toggle") && st.editor_open {
                        Value::Array(
                            visible(st.scroll)
                                .iter()
                                .enumerate()
                                .map(|(slot, &idx)| json!({
                                    "path": format!("0/card/outer-scroll/table-scroll/row{slot}/0/0"),
                                    "name": null, "type": "Toggle",
                                    "value": if st.selected[idx] { "true" } else { "false" },
                                    "shown": true, "enabled": true, "children": 0,
                                    "ancestors": [], "classes": []
                                }))
                                .collect(),
                        )
                    } else if req["name"].as_str() == Some("primary-text") && st.editor_open {
                        Value::Array(
                            visible(st.scroll)
                                .iter()
                                .enumerate()
                                .map(|(slot, &idx)| json!({
                                    "path": format!("0/card/outer-scroll/table-scroll/row{slot}/1/0"),
                                    "name": "primary-text", "type": "SIText",
                                    "text": names[idx],
                                    "shown": true, "enabled": true, "children": 0,
                                    "ancestors": ["player-name-button-template"], "classes": []
                                }))
                                .collect(),
                        )
                    } else {
                        json!([])
                    };
                    json!({ "matches": matches })
                }
                "ui_set_value" => {
                    assert_eq!(req["path"], json!("0/card/outer-scroll/table-scroll"));
                    st.scroll = req["value"].as_f64().unwrap();
                    json!({ "value": st.scroll, "max": 250.0 })
                }
                "ui_press" => {
                    let path = req["path"].as_str().unwrap();
                    if req["toggle"] == json!(true) {
                        let slot: usize = path
                            .strip_prefix("0/card/outer-scroll/table-scroll/row")
                            .and_then(|s| s.strip_suffix("/0"))
                            .and_then(|s| s.parse().ok())
                            .expect("valid bound row cell path");
                        let idx = visible(st.scroll)[slot];
                        st.selected[idx] = !st.selected[idx];
                    } else {
                        match path {
                            "0/card/g1" => {}
                            "0/card/edit" => {
                                st.editor_open = true;
                                st.scroll = 0.0;
                                st.selected = st.saved;
                            }
                            "0/card/confirm" => {
                                st.saved = st.selected;
                                st.editor_open = false;
                            }
                            "0/card/cancel" => {
                                st.selected = st.saved;
                                st.editor_open = false;
                            }
                            other => panic!("unexpected press {other}"),
                        }
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id, "ok": true, "result": result }).to_string()
        });

        let _env = BridgeEnv::set(server.addr());

        // Dry run sees players below the fold (João Neves and Tomás Araújo).
        let preview = mentoring_group_set(&json!({
            "group": "Group 1",
            "players": ["Anatolii Trubin", "Tomás Araújo"],
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(preview["changed"], json!(false));
        assert_eq!(preview["before"], json!(["Anatolii Trubin", "João Neves"]));

        // Apply unticks João Neves (below the fold) and ticks Tomás Araújo (below the fold).
        let applied = mentoring_group_set(&json!({
            "group": "Group 1",
            "players": ["Anatolii Trubin", "Tomás Araújo"],
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(applied["changed"], json!(true));
        assert_eq!(applied["before"], json!(["Anatolii Trubin", "João Neves"]));
        assert_eq!(applied["after"], json!(["Anatolii Trubin", "Tomás Araújo"]));
        assert_eq!(applied["editor_closed"], json!(true));
        assert_eq!(state.lock().unwrap().saved, [true, false, false, true]);
    }

    #[test]
    fn schedule_event_matching_maps_verified_fm27_interop_events() {
        use schedule_manage::{
            discover_schedule_actions, extract_bound_schedules, match_schedule_event_action,
        };
        assert_eq!(
            match_schedule_event_action("EventFmxCopyTrainingWeek"),
            Some("copy_week")
        );
        assert_eq!(
            match_schedule_event_action("EventFmxPasteTrainingWeek"),
            Some("paste_week")
        );
        assert_eq!(
            match_schedule_event_action("EventFmxResetTrainingWeek"),
            Some("reset_week")
        );
        assert_eq!(
            match_schedule_event_action("EventFmxClearTrainingSchedule"),
            Some("clear_week")
        );
        assert_eq!(
            match_schedule_event_action("EventFmxCreateCustomTrainingSchedule"),
            Some("create_custom")
        );
        assert_eq!(
            match_schedule_event_action("EventFmxBeginCustomTrainingSchedule"),
            Some("create_custom")
        );
        assert_eq!(
            match_schedule_event_action("EventFmxSaveCustomTrainingSchedule"),
            Some("save_custom")
        );
        assert_eq!(
            match_schedule_event_action("EventFmxConfirmTrainingSchedule"),
            Some("save_custom")
        );
        assert_eq!(
            match_schedule_event_action("EventFmxDeleteCustomTrainingSchedule"),
            Some("delete_custom")
        );
        assert_eq!(
            match_schedule_event_action("EventFmxRequestDeleteCustomTrainingSchedule"),
            Some("delete_custom")
        );
        assert_eq!(match_schedule_event_action("EventFmxContinueGame"), None);

        let copy_btn = element("0/cal/tb/copy", Some("CopyWeekBtn"), "", None, &[]);
        let mut hidden_btn = element("0/cal/tb/hidden", None, "", None, &[]);
        hidden_btn.shown = false;
        let reset_btn = element("0/cal/tb/reset", Some("ResetWeekBtn"), "", None, &[]);
        let items = vec![
            json!({
                "path": "0/cal/tb/copy",
                "events": [{"type": "GenericActionEventContext", "event_name": "EventFmxCopyTrainingWeek"}]
            }),
            json!({
                "path": "0/cal/tb/hidden",
                "events": [{"type": "GenericActionEventContext", "event_name": "EventFmxClearTrainingSchedule"}]
            }),
            json!({
                "path": "0/cal/tb/reset",
                "events": [{"type": "EventToPluginContext", "event_name": "EventFmxResetTrainingWeek"}]
            }),
        ];
        let discovered = discover_schedule_actions(&[copy_btn, hidden_btn, reset_btn], &items);
        assert_eq!(discovered.len(), 2);
        assert_eq!(discovered[0].action, "copy_week");
        assert_eq!(discovered[0].element.path, "0/cal/tb/copy");
        assert_eq!(discovered[1].action, "reset_week");
        assert_eq!(discovered[1].element.path, "0/cal/tb/reset");

        let records = json!({
            "records": [
                {"path": "Training.CustomTrainingScheduleBinding", "record": {"ScheduleName": "Gegenpress Custom"}},
                {"path": "Training.TrainingCalendarBinding", "record": {"CurrentSchedule": "Balanced"}}
            ]
        });
        assert_eq!(
            extract_bound_schedules(&records),
            vec!["Gegenpress Custom".to_owned(), "Balanced".to_owned()]
        );
    }

    #[test]
    fn training_schedule_manage_validates_arguments_before_the_game() {
        let code = |args: Value| training_schedule_manage(&args).unwrap_err().code;
        assert_eq!(code(json!({"action": "bogus"})), Code::InvalidArgument);
        assert_eq!(code(json!({"date": "2029-99-01"})), Code::InvalidArgument);
        assert_eq!(
            code(json!({"action": "reset_week", "take_control": "never"})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"action": "select_schedule", "confirm": true})),
            Code::InvalidArgument
        );
    }

    #[test]
    fn training_schedule_manage_read_dry_run_and_confirmed_reset_with_modal() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        };

        let modal_open = Arc::new(AtomicBool::new(false));
        let reset_applied = Arc::new(AtomicBool::new(false));
        let pressed = Arc::new(Mutex::new(Vec::<String>::new()));

        let modal_srv = modal_open.clone();
        let reset_srv = reset_applied.clone();
        let pressed_srv = pressed.clone();

        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec![TRAINING_SCREEN];
                    if modal_srv.load(Ordering::SeqCst) {
                        panels.push(MODAL_DIALOG);
                    }
                    json!({ "phase": "in_game", "open_panels": panels })
                }
                "ui_find" => {
                    let name = req["name"].as_str();
                    let kind = req["type"].as_str();
                    let under = req["under"].as_str();
                    let matches = if name == Some(TRAINING_CALENDAR) {
                        json!([{
                            "path": "0/cal", "name": TRAINING_CALENDAR, "type": "VisualElement",
                            "shown": true, "enabled": true, "children": 3, "ancestors": [], "classes": []
                        }])
                    } else if name == Some(TRAINING_SCREEN) {
                        json!([{
                            "path": "0/screen", "name": TRAINING_SCREEN, "type": "Panel",
                            "shown": true, "enabled": true, "children": 2, "ancestors": [], "classes": []
                        }])
                    } else if name == Some(MODAL_DIALOG) {
                        if modal_srv.load(Ordering::SeqCst) {
                            json!([{
                                "path": "0/modal", "name": MODAL_DIALOG, "type": "Panel",
                                "shown": true, "enabled": true, "children": 3, "ancestors": [], "classes": []
                            }])
                        } else {
                            json!([])
                        }
                    } else if name == Some(MONTH_DROPDOWN) {
                        json!([{
                            "path": "0/cal/month", "name": MONTH_DROPDOWN, "type": "SIDropdown",
                            "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIButton") && under == Some("0/modal") {
                        json!([
                            {
                                "path": "0/modal/confirm", "name": "confirm", "type": "SIButton",
                                "shown": true, "enabled": true, "children": 1,
                                "ancestors": ["si-visible-primary"], "classes": []
                            },
                            {
                                "path": "0/modal/cancel", "name": "cancel", "type": "SIButton",
                                "shown": true, "enabled": true, "children": 1,
                                "ancestors": ["si-visible-secondary"], "classes": []
                            }
                        ])
                    } else if kind == Some("SIText") && under == Some("0/modal") {
                        json!([
                            {
                                "path": "0/modal/title", "name": "dialog-title", "type": "SIText",
                                "text": "Reset Training Week", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/modal/desc", "name": "dialog-description", "type": "SIText",
                                "text": "Reset all sessions in this week to default?", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/modal/confirm/lbl", "name": null, "type": "SIText",
                                "text": "Confirm", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["si-visible-primary"], "classes": []
                            }
                        ])
                    } else if kind == Some("SIButton")
                        && (under == Some("0/cal") || under == Some("0/screen"))
                    {
                        json!([
                            {
                                "path": "0/cal/tb/copy", "name": "CopyBtn", "type": "SIButton",
                                "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/cal/tb/paste", "name": "PasteBtn", "type": "SIButton",
                                "shown": true, "enabled": false, "children": 1, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/cal/tb/reset", "name": "ResetBtn", "type": "SIButton",
                                "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/cal/w0/1/0/1/0/0/b", "name": null, "type": "SIButton",
                                "shown": true, "enabled": true, "children": 1,
                                "ancestors": [SESSION_ITEM_ANCHOR], "classes": []
                            }
                        ])
                    } else if kind == Some("SIDropdown") && under == Some("0/cal") {
                        json!([
                            {
                                "path": "0/cal/month", "name": MONTH_DROPDOWN, "type": "SIDropdown",
                                "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/cal/sched_dd", "name": "ScheduleDropdown", "type": "SIDropdown",
                                "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                            }
                        ])
                    } else if kind == Some("SIText") && under == Some("0/cal/month") {
                        json!([{
                            "path": "0/cal/month/t", "name": null, "type": "SIText",
                            "text": "December 2029", "shown": true, "enabled": true,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIText") && under == Some("0/cal/sched_dd") {
                        json!([{
                            "path": "0/cal/sched_dd/t", "name": null, "type": "SIText",
                            "text": "Balanced", "shown": true, "enabled": true,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIText") && under == Some("0/cal/tb") {
                        json!([
                            {
                                "path": "0/cal/tb/copy/t", "name": null, "type": "SIText",
                                "text": "Copy Week", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/cal/tb/paste/t", "name": null, "type": "SIText",
                                "text": "Paste Week", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/cal/tb/reset/t", "name": null, "type": "SIText",
                                "text": "Reset Week", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [], "classes": []
                            }
                        ])
                    } else if name == Some("Name") && under == Some("0/cal/w0/1/0/1/0/0/b") {
                        let session = if reset_srv.load(Ordering::SeqCst) {
                            "General - Overall"
                        } else {
                            "Physical - Quickness"
                        };
                        json!([{
                            "path": "0/cal/w0/1/0/1/0/0/b/t", "name": "Name", "type": "SIText",
                            "text": session, "shown": true, "enabled": true,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIText") {
                        json!([{
                            "path": "0/cal/w0/1/0/0/0", "name": null, "type": "SIText",
                            "text": "10", "shown": true, "enabled": true,
                            "children": 0, "ancestors": ["Header"], "classes": []
                        }])
                    } else {
                        json!([])
                    };
                    json!({ "matches": matches })
                }
                "ui_bindings" => {
                    if req.get("filter").is_some() {
                        json!({
                            "items": [],
                            "records": [{
                                "path": "Training.CustomTrainingScheduleBinding",
                                "record": { "ScheduleName": "Custom High Press" }
                            }]
                        })
                    } else {
                        json!({
                            "items": [
                                {
                                    "path": "0/cal/tb/copy",
                                    "events": [{ "type": "GenericActionEventContext", "event_name": "EventFmxCopyTrainingWeek" }]
                                },
                                {
                                    "path": "0/cal/tb/paste",
                                    "events": [{ "type": "GenericActionEventContext", "event_name": "EventFmxPasteTrainingWeek" }]
                                },
                                {
                                    "path": "0/cal/tb/reset",
                                    "events": [{ "type": "GenericActionEventContext", "event_name": "EventFmxResetTrainingWeek" }]
                                }
                            ]
                        })
                    }
                }
                "ui_press" => {
                    let p = req["path"].as_str().unwrap().to_owned();
                    pressed_srv.lock().unwrap().push(p.clone());
                    match p.as_str() {
                        "0/cal/tb/reset" => modal_srv.store(true, Ordering::SeqCst),
                        "0/modal/confirm" | "0/modal/confirm/lbl" => {
                            modal_srv.store(false, Ordering::SeqCst);
                            reset_srv.store(true, Ordering::SeqCst);
                        }
                        other => panic!("unexpected press {other}"),
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id, "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Read action: presses nothing, reports available actions, dropdowns, bound schedules, and week.
        let read = training_schedule_manage(&json!({})).unwrap();
        assert_eq!(read["action"], json!("read"));
        assert_eq!(read["confirmed"], json!(false));
        assert_eq!(read["bound_schedules"], json!(["Custom High Press"]));
        assert_eq!(read["schedule_dropdowns"][0]["label"], json!("Balanced"));
        assert_eq!(
            read["week"]["days"][0]["slots"][0]["session"],
            json!("Physical - Quickness")
        );
        assert!(pressed.lock().unwrap().is_empty());

        // 2. Dry-run copy_week and reset_week: presses nothing, marks ready.
        let dry_copy = training_schedule_manage(&json!({"action": "copy_week"})).unwrap();
        assert_eq!(dry_copy["confirmed"], json!(false));
        assert_eq!(dry_copy["ready"], json!(true));
        let dry_reset =
            training_schedule_manage(&json!({"action": "reset_week", "confirm": false})).unwrap();
        assert_eq!(dry_reset["confirmed"], json!(false));
        assert_eq!(dry_reset["ready"], json!(true));
        assert!(pressed.lock().unwrap().is_empty());

        // 3. Confirmed paste_week when disabled returns PreconditionFailed with available_actions.
        let disabled_err =
            training_schedule_manage(&json!({"action": "paste_week", "confirm": true}))
                .unwrap_err();
        assert_eq!(disabled_err.code, Code::PreconditionFailed);
        assert!(disabled_err.details.as_ref().unwrap()["available_actions"].is_array());

        // 4. Confirmed reset_week presses reset button, confirms modal, and reads updated week back.
        let done =
            training_schedule_manage(&json!({"action": "reset_week", "confirm": true})).unwrap();
        assert_eq!(done["confirmed"], json!(true));
        assert_eq!(done["event"], json!("EventFmxResetTrainingWeek"));
        assert_eq!(done["modal"]["title"], json!("Reset Training Week"));
        assert_eq!(
            done["week"]["days"][0]["slots"][0]["session"],
            json!("General - Overall")
        );
        assert_eq!(pressed.lock().unwrap()[0], "0/cal/tb/reset");
    }

    #[test]
    fn training_coaches_manage_validates_arguments_before_the_game() {
        let code = |args: Value| training_coaches_manage(&args).unwrap_err().code;
        assert_eq!(code(json!({"action": "bogus"})), Code::InvalidArgument);
        assert_eq!(code(json!({"action": "assign"})), Code::InvalidArgument);
        assert_eq!(
            code(json!({"action": "assign", "coach": "Rui Pedro"})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"action": "unassign", "category": "Attacking"})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"action": "assign", "coach": "", "category": 0})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"action": "assign", "coach": "Rui Pedro", "category": true})),
            Code::InvalidArgument
        );
    }

    #[test]
    fn coaches_parsers_combine_bound_records_and_ui_rows() {
        use coaches_manage::{
            CategoryTarget, coaches_subtab_hint, merge_coaches_and_categories,
            parse_bound_categories, parse_bound_coaches, resolve_category_index,
            resolve_coach_index,
        };

        let subtabs = json!({
            "subtabs": [
                { "parent": "Training", "label": "Intensity", "action": "None" },
                { "parent": "Training", "label": "Preparadores", "action": "CoachAssignments" }
            ]
        });
        assert_eq!(
            coaches_subtab_hint(&subtabs),
            Some((Some("Training".to_owned()), "Preparadores".to_owned()))
        );

        let ratings = json!({
            "records": [
                { "path": "Training.TrainingCategoryCoachRatingsReference.0", "record": { "CategoryName": "Attacking", "Rating": 4.5 } },
                { "path": "Training.TrainingCategoryCoachRatingsReference.1", "record": { "CategoryName": "Defending", "Rating": 4.0 } }
            ]
        });
        let workloads = json!({
            "records": [
                { "path": "Training.TrainingCategoryWorkloadsReference.0", "record": { "CategoryName": "Attacking", "Workload": "Light" } },
                { "path": "Training.TrainingCategoryWorkloadsReference.1", "record": { "CategoryName": "Defending", "Workload": "Average" } }
            ]
        });
        let categories = parse_bound_categories(Some(&ratings), Some(&workloads));
        assert_eq!(categories.len(), 2);
        assert_eq!(categories[0].name, "Attacking");
        assert_eq!(categories[0].rating, Some(json!(4.5)));
        assert_eq!(categories[0].workload.as_deref(), Some("Light"));

        let assignments = json!({
            "records": [
                {
                    "path": "Training.CoachAssignmentReference.0",
                    "record": { "CoachName": "João Tralhão", "JobTitle": "Assistant Manager", "Workload": "Light", "CategoryName": "Attacking", "Assigned": true }
                }
            ]
        });
        let bound_coaches = parse_bound_coaches(Some(&assignments));
        assert_eq!(bound_coaches.len(), 1);
        assert_eq!(bound_coaches[0].assigned_categories, vec!["Attacking"]);

        let texts = vec![
            element(
                "0/coaches/rows/0/name/primary-text",
                Some("primary-text"),
                "João Tralhão",
                None,
                &["staff-name-button-template"],
            ),
            element(
                "0/coaches/rows/1/name/primary-text",
                Some("primary-text"),
                "Nuno Gomes",
                None,
                &["staff-name-button-template"],
            ),
        ];
        let toggles = vec![
            element("0/coaches/rows/0/c0/t", None, "", Some("true"), &[]),
            element("0/coaches/rows/0/c1/t", None, "", Some("false"), &[]),
            element("0/coaches/rows/1/c0/t", None, "", Some("false"), &[]),
            element("0/coaches/rows/1/c1/t", None, "", Some("true"), &[]),
        ];
        let (coaches, merged_cats) =
            merge_coaches_and_categories(&texts, &toggles, &[], &[], bound_coaches, categories);
        assert_eq!(coaches.len(), 2);
        assert_eq!(coaches[0].role.as_deref(), Some("Assistant Manager"));
        assert_eq!(coaches[0].assigned_categories, vec!["Attacking"]);
        assert_eq!(coaches[1].assigned_categories, vec!["Defending"]);

        assert_eq!(resolve_coach_index(&coaches, "nuno gomes"), Some(1));
        assert_eq!(
            resolve_category_index(&merged_cats, &CategoryTarget::Label("defending".into())),
            Some(1)
        );
        assert_eq!(
            resolve_category_index(&merged_cats, &CategoryTarget::Label("0".into())),
            Some(0)
        );
        assert_eq!(
            resolve_category_index(&merged_cats, &CategoryTarget::Index(1)),
            Some(1)
        );
    }

    /// The nine categories the Portuguese client binds (live 2026-12-09).
    fn portuguese_categories() -> Vec<coaches_manage::CoachCategory> {
        [
            "Atacaer - Táctica",
            "Ofensivo - Técnico",
            "Defender - Táctica",
            "Defensivo - Técnico",
            "Posse - Táctica",
            "Técnica - Posse",
            "Guarda-Redes",
            "Físico",
            "Bolas Paradas",
        ]
        .iter()
        .map(|name| coaches_manage::CoachCategory {
            name: (*name).to_owned(),
            rating: None,
            workload: None,
        })
        .collect()
    }

    const COACH_NAMES: [&str; 8] = [
        "Aurelio Nunes",
        "Albert Stuivenberg",
        "Terry Mason",
        "Iñaki Caña",
        "Nicolas Jover",
        "Joselete",
        "Toby Griffiths",
        "Eoin Clarkin",
    ];

    fn coach_name(path: &str, name: &str) -> Element {
        element(
            path,
            Some("primary-text"),
            name,
            None,
            &["staff-name-button-template"],
        )
    }

    #[test]
    fn trailing_coach_header_is_not_a_training_category_in_en_or_pt() {
        use coaches_manage::{merge_coaches_and_categories, remove_row_selectors};

        // #237: no useful bound records, eight coaches, nine training columns, then
        // the pinned name header. The checkboxes may arrive in separate type queries.
        let en = [
            "Att. Tactical",
            "Att. Technical",
            "Def. Tactical",
            "Def. Technical",
            "Poss. Tactical",
            "Poss. Technical",
            "Goalkeeping",
            "Fitness",
            "Set Pieces",
        ];
        let pt = [
            "Táct At",
            "Técn At",
            "Táct Def",
            "Técn Def",
            "Táct Posse",
            "Técn Posse",
            "Guarda-Redes",
            "Físico",
            "TBP",
        ];
        // Cover both shared header/body keys and a body pane with a different column offset.
        for (name_header, labels, offset) in [("Coach", en, 0), ("Preparador", pt, 2)] {
            let mut texts: Vec<_> = labels
                .iter()
                .enumerate()
                .map(|(c, label)| {
                    element(
                        &format!("0/h/scroll/{c}/text"),
                        None,
                        label,
                        None,
                        &["ColumnHeader"],
                    )
                })
                .collect();
            texts.push(element(
                "0/h/pinned/0/text",
                None,
                name_header,
                None,
                &["ColumnHeader"],
            ));
            let mut toggles = Vec::new();
            for (r, name) in COACH_NAMES.iter().enumerate() {
                let row = format!("0/table/{r}");
                texts.push(coach_name(&format!("{row}/name/text"), name));
                toggles.push(element(
                    &format!("{row}/select/t"),
                    None,
                    "",
                    Some("true"),
                    &["SelectionCell"],
                ));
                // Interleave control types rather than relying on checkbox discovery order.
                for c in [0, 2, 4, 6, 8, 1, 3, 5, 7] {
                    let checked = r != 7 && (c == r || c == 8);
                    toggles.push(element(
                        &format!("{row}/cells/{}/t", c + offset),
                        None,
                        "",
                        Some(if checked { "true" } else { "false" }),
                        &[],
                    ));
                }
            }
            remove_row_selectors(&mut toggles, &[]);
            let (rows, categories) =
                merge_coaches_and_categories(&texts, &toggles, &[], &[], vec![], vec![]);
            assert_eq!(
                categories
                    .iter()
                    .map(|cat| cat.name.as_str())
                    .collect::<Vec<_>>(),
                labels
            );
            assert_eq!(rows.len(), 8);
            for (r, coach) in rows.iter().enumerate() {
                assert_eq!(coach.name, COACH_NAMES[r]);
                assert_eq!(coach.cells.len(), 9);
                let mut expected = Vec::new();
                for (c, cell) in coach.cells.iter().enumerate() {
                    let checked = r != 7 && (c == r || c == 8);
                    assert_eq!(
                        (cell.category_index, cell.category.as_str(), cell.assigned),
                        (c, labels[c], checked)
                    );
                    assert_eq!(
                        cell.toggle_path.as_deref(),
                        Some(format!("0/table/{r}/cells/{}/t", c + offset).as_str())
                    );
                    if checked {
                        expected.push(labels[c]);
                    }
                }
                assert_eq!(coach.assigned_categories, expected);
            }
        }
    }

    #[test]
    fn coach_checkboxes_stay_in_their_own_rows_beside_a_repeated_name() {
        use coaches_manage::merge_coaches_and_categories;

        // Live 2026-12-09: eight table rows, then the first coach's name again outside the
        // table. Before, that name widened every row to the whole card: each coach got all
        // 80 controls (72 assignments + 8 selectors) and "Category 9" .. "Category 79" were invented.
        let table = "0/6/0/0/1/0/2/0/1";
        let mut texts: Vec<Element> = COACH_NAMES
            .iter()
            .enumerate()
            .map(|(r, name)| coach_name(&format!("{table}/{r}/0/0/0/0"), name))
            .collect();
        texts.push(coach_name("0/6/0/0/0/3/1/0/0", "Aurelio Nunes"));
        // The live stream includes one Toggle/ExpandedToggle in a SelectionCell beside
        // each coach's nine category checkboxes. Keep selector 0 on to make a leaked
        // row radio observable, not just an off-by-one count.
        let mut toggles = Vec::new();
        let mut selection_cells = Vec::new();
        for r in 0..COACH_NAMES.len() {
            let select_path = format!("{table}/{r}/select");
            selection_cells.push(element(&select_path, None, "", None, &[]));
            toggles.push(Element::parse(&json!({
                "type": if r % 2 == 0 { "Toggle" } else { "ExpandedToggle" },
                "path": format!("{select_path}/radio"), "shown": true,
                "value": if r == 0 { "true" } else { "false" },
            })));
            for c in 0..9 {
                // Row r takes category r % 9.
                let on = c == r % 9;
                toggles.push(element(
                    &format!("{table}/{r}/{}/0/0", c + 1),
                    None,
                    "",
                    Some(if on { "true" } else { "false" }),
                    &[],
                ));
            }
        }
        assert_eq!(toggles.len(), 80);
        coaches_manage::remove_row_selectors(&mut toggles, &selection_cells);
        assert_eq!(toggles.len(), 72);
        let (coaches, categories) = merge_coaches_and_categories(
            &texts,
            &toggles,
            &[],
            &[],
            Vec::new(),
            portuguese_categories(),
        );
        assert_eq!(categories.len(), 9);
        assert!(categories.iter().all(|c| !c.name.starts_with("Category ")));
        assert_eq!(coaches.len(), 8, "the repeated name is folded into its row");
        for (r, coach) in coaches.iter().enumerate() {
            assert_eq!(coach.name, COACH_NAMES[r]);
            assert_eq!(coach.row_path.as_deref(), Some(&*format!("{table}/{r}")));
            assert_eq!(coach.cells.len(), 9);
            assert_eq!(
                coach.assigned_categories,
                vec![categories[r % 9].name.clone()]
            );
            assert_eq!(
                coach.cells[r % 9].toggle_path.as_deref(),
                Some(&*format!("{table}/{r}/{}/0/0", r % 9 + 1))
            );
        }
    }

    /// Nine toggles per row, row `r` taking category `2 * r`, at `{row}/{wrap}{c}/t`.
    fn coach_toggles(rows: usize, row: impl Fn(usize) -> String, wrap: &str) -> Vec<Element> {
        let mut toggles = Vec::new();
        for r in 0..rows {
            for c in 0..9 {
                toggles.push(element(
                    &format!("{}/{wrap}{c}/t", row(r)),
                    None,
                    "",
                    Some(if c == 2 * r { "true" } else { "false" }),
                    &[],
                ));
            }
        }
        toggles
    }

    fn assert_rows_mapped(coaches: &[coaches_manage::CoachRow], rows: usize) {
        let categories = portuguese_categories();
        assert_eq!(coaches.len(), rows);
        for (r, coach) in coaches.iter().enumerate() {
            assert_eq!(coach.cells.len(), 9, "{}", coach.name);
            assert_eq!(
                coach.assigned_categories,
                vec![categories[2 * r].name.clone()]
            );
        }
    }

    #[test]
    fn coach_checkboxes_behind_a_wrapper_in_their_row_keep_their_columns() {
        use coaches_manage::merge_coaches_and_categories;

        // FM 27's StreamedTable: the name and the cells sit a few containers below the row
        // root. Keyed from the row root, every toggle read column "0" and no row mapped.
        let texts: Vec<Element> = COACH_NAMES[..3]
            .iter()
            .enumerate()
            .map(|(r, name)| coach_name(&format!("0/t/{r}/0/0/n/0"), name))
            .collect();
        let toggles = coach_toggles(3, |r| format!("0/t/{r}"), "0/1/0/");
        let (coaches, _) = merge_coaches_and_categories(
            &texts,
            &toggles,
            &[],
            &[],
            Vec::new(),
            portuguese_categories(),
        );
        assert_rows_mapped(&coaches, 3);
        assert_eq!(coaches[1].row_path.as_deref(), Some("0/t/1"));
        assert_eq!(
            coaches[1].cells[2].toggle_path.as_deref(),
            Some("0/t/1/0/1/0/2/t")
        );
    }

    #[test]
    fn one_coach_or_a_wrapped_separate_grid_still_maps_its_rows() {
        use coaches_manage::merge_coaches_and_categories;

        // One coach, checkboxes in a grid apart from the name: the only group is the whole
        // card ("0"), so the row's cells are found past it.
        let texts = vec![coach_name("0/names/0/n/0", COACH_NAMES[0])];
        let toggles = coach_toggles(1, |r| format!("0/grid/{r}/w"), "");
        let (coaches, _) = merge_coaches_and_categories(
            &texts,
            &toggles,
            &[],
            &[],
            Vec::new(),
            portuguese_categories(),
        );
        assert_rows_mapped(&coaches, 1);

        // Three coaches, a separate grid whose rows wrap their cells.
        let texts: Vec<Element> = COACH_NAMES[..3]
            .iter()
            .enumerate()
            .map(|(r, name)| coach_name(&format!("0/t/names/{r}/n/0"), name))
            .collect();
        let toggles = coach_toggles(3, |r| format!("0/t/grid/{r}/w/0"), "");
        let (coaches, _) = merge_coaches_and_categories(
            &texts,
            &toggles,
            &[],
            &[],
            Vec::new(),
            portuguese_categories(),
        );
        assert_rows_mapped(&coaches, 3);
    }

    #[test]
    fn a_wrapped_row_with_two_checkboxes_per_column_is_still_refused() {
        use coaches_manage::merge_coaches_and_categories;

        let texts: Vec<Element> = COACH_NAMES[..2]
            .iter()
            .enumerate()
            .map(|(r, name)| coach_name(&format!("0/t/{r}/0/0/n/0"), name))
            .collect();
        let mut toggles = Vec::new();
        for r in 0..2 {
            for c in 0..9 {
                for leaf in ["a", "b"] {
                    toggles.push(element(
                        &format!("0/t/{r}/0/1/0/{c}/{leaf}"),
                        None,
                        "",
                        Some("false"),
                        &[],
                    ));
                }
            }
        }
        let (coaches, categories) = merge_coaches_and_categories(
            &texts,
            &toggles,
            &[],
            &[],
            Vec::new(),
            portuguese_categories(),
        );
        assert_eq!(categories.len(), 9);
        assert!(coaches.iter().all(|c| c.cells.is_empty()));
    }

    #[test]
    fn coach_preview_is_ready_only_when_apply_would_act() {
        use coaches_manage::{CoachCell, CoachRow, card_level_buttons, cell_ready};

        let row = |name: &str, path: &str, cells: Vec<CoachCell>| CoachRow {
            name: name.to_owned(),
            role: None,
            workload: None,
            row_path: Some(path.to_owned()),
            select_path: None,
            assigned_categories: Vec::new(),
            cells,
        };
        let button = |path: &str, enabled: bool| {
            let mut b = element(path, Some("button"), "", None, &[]);
            b.enabled = enabled;
            b
        };
        // The target's row is unmapped; another coach's row has an enabled Assign button.
        let in_other_row = button("0/t/1/0/3/b", true);
        let cell = CoachCell {
            category_index: 0,
            category: "Físico".to_owned(),
            assigned: false,
            enabled: true,
            toggle_path: None,
            assign_button: Some(in_other_row.clone()),
            unassign_button: None,
        };
        let coaches = vec![
            row("Aurelio Nunes", "0/t/0", Vec::new()),
            row("Terry Mason", "0/t/1", vec![cell]),
        ];
        let buttons = vec![in_other_row];
        // Apply refuses (no card-level button), so the preview is not ready.
        assert!(card_level_buttons(&coaches, &buttons).is_empty());
        assert!(!cell_ready(&coaches, 0, 0, true, &buttons));
        // The other coach's own cell is ready.
        assert!(cell_ready(&coaches, 1, 0, true, &buttons));
        // Its cell has no Unassign button and no toggle: apply has nothing to press.
        assert!(!cell_ready(&coaches, 1, 0, false, &[]));

        // A card-level button outside every row: both act on the selection.
        let buttons = vec![buttons[0].clone(), button("0/toolbar/assign", true)];
        assert_eq!(card_level_buttons(&coaches, &buttons).len(), 1);
        assert!(cell_ready(&coaches, 0, 0, true, &buttons));
        let disabled = vec![button("0/toolbar/assign", false)];
        assert!(!cell_ready(&coaches, 0, 0, true, &disabled));
    }

    #[test]
    fn coach_checkboxes_in_a_separate_grid_split_into_one_group_per_row() {
        use coaches_manage::merge_coaches_and_categories;

        // Names in a frozen column, checkboxes in a grid beside it: no row holds both.
        let mut texts: Vec<Element> = COACH_NAMES[..3]
            .iter()
            .enumerate()
            .map(|(r, name)| coach_name(&format!("0/t/names/{r}/n/0"), name))
            .collect();
        texts.push(coach_name("0/side/0/0", "Aurelio Nunes"));
        let mut toggles = Vec::new();
        for r in 0..3 {
            for c in 0..9 {
                toggles.push(element(
                    &format!("0/t/grid/{r}/{c}/t"),
                    None,
                    "",
                    Some(if c == 2 * r { "true" } else { "false" }),
                    &[],
                ));
            }
        }
        let (coaches, categories) = merge_coaches_and_categories(
            &texts,
            &toggles,
            &[],
            &[],
            Vec::new(),
            portuguese_categories(),
        );
        assert_eq!(categories.len(), 9);
        assert_eq!(coaches.len(), 3);
        for (r, coach) in coaches.iter().enumerate() {
            assert_eq!(coach.cells.len(), 9);
            assert_eq!(
                coach.assigned_categories,
                vec![categories[2 * r].name.clone()]
            );
        }
    }

    #[test]
    fn coach_rows_that_do_not_match_the_categories_get_no_cells() {
        use coaches_manage::merge_coaches_and_categories;

        // Ten checkboxes per row for nine categories and no header to place them: the row is
        // left without cells rather than mapped to a guessed column or "Category 9".
        let texts: Vec<Element> = COACH_NAMES[..2]
            .iter()
            .enumerate()
            .map(|(r, name)| coach_name(&format!("0/t/{r}/0/0"), name))
            .collect();
        let toggles: Vec<Element> = (0..2)
            .flat_map(|r| {
                (0..10).map(move |c| {
                    element(&format!("0/t/{r}/{}/t", c + 1), None, "", Some("true"), &[])
                })
            })
            .collect();
        let (coaches, categories) = merge_coaches_and_categories(
            &texts,
            &toggles,
            &[],
            &[],
            Vec::new(),
            portuguese_categories(),
        );
        assert_eq!(categories.len(), 9);
        assert_eq!(coaches.len(), 2);
        assert!(coaches.iter().all(|c| c.cells.is_empty()));
        assert!(coaches.iter().all(|c| c.assigned_categories.is_empty()));

        // With the header's columns the extra checkbox column is ignored.
        let mut with_header = texts.clone();
        with_header.push(element("0/h/0/l", None, "Preparador", None, &["Header"]));
        for (c, cat) in portuguese_categories().iter().enumerate() {
            with_header.push(element(
                &format!("0/h/{}/l", c + 1),
                None,
                &cat.name,
                None,
                &["Header"],
            ));
        }
        let (coaches, _) = merge_coaches_and_categories(
            &with_header,
            &toggles,
            &[],
            &[],
            Vec::new(),
            portuguese_categories(),
        );
        // Ten columns, one per category plus one no header names: still not one to one.
        assert!(coaches.iter().all(|c| c.cells.is_empty()));
        let nine: Vec<Element> = toggles
            .iter()
            .filter(|t| !t.path.contains("/10/"))
            .cloned()
            .collect();
        let (coaches, _) = merge_coaches_and_categories(
            &with_header,
            &nine,
            &[],
            &[],
            Vec::new(),
            portuguese_categories(),
        );
        assert!(coaches.iter().all(|c| c.cells.len() == 9));
    }

    #[test]
    fn training_coaches_manage_read_dry_run_assign_and_assistant_assign_flow() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use coaches_manage::{
            EVENT_ASSIGN_COACH, EVENT_ASSISTANT_ASSIGN, EVENT_CLEAR_COACHES, EVENT_UNASSIGN_COACH,
        };
        use std::sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        };

        struct State {
            coaches_open: bool,
            modal_open: bool,
            // [coach_idx][cat_idx]: 2 coaches x 2 categories
            assigned: [[bool; 2]; 2],
            pressed: Vec<String>,
        }

        let state = Arc::new(Mutex::new(State {
            coaches_open: false,
            modal_open: false,
            assigned: [[true, false], [false, false]],
            pressed: Vec::new(),
        }));
        let clear_enabled = Arc::new(AtomicBool::new(false));

        let st_srv = state.clone();
        let clear_srv = clear_enabled.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let mut st = st_srv.lock().unwrap();
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec![TRAINING_SCREEN];
                    if st.coaches_open {
                        panels.push("TrainingCoachesCard");
                    }
                    if st.modal_open {
                        panels.push(MODAL_DIALOG);
                    }
                    json!({ "phase": "in_game", "open_panels": panels })
                }
                "ui_find" => {
                    let name = req["name"].as_str();
                    let kind = req["type"].as_str();
                    let under = req["under"].as_str();
                    let matches = if name == Some("TrainingCoachesCard") && st.coaches_open {
                        json!([{
                            "path": "0/coaches", "name": "TrainingCoachesCard", "type": "Panel",
                            "shown": true, "enabled": true, "children": 4, "ancestors": [], "classes": []
                        }])
                    } else if name == Some(MODAL_DIALOG) && st.modal_open {
                        json!([{
                            "path": "0/modal", "name": MODAL_DIALOG, "type": "Panel",
                            "shown": true, "enabled": true, "children": 2, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIButton") && under == Some("0/modal") {
                        json!([{
                            "path": "0/modal/confirm", "name": "confirm", "type": "SIButton",
                            "shown": true, "enabled": true, "children": 1,
                            "ancestors": ["si-visible-primary"], "classes": []
                        }])
                    } else if kind == Some("SIText") && under == Some("0/modal") {
                        json!([
                            {
                                "path": "0/modal/title", "name": "dialog-title", "type": "SIText",
                                "text": "Auto Assign Coaches", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/modal/desc", "name": "dialog-description", "type": "SIText",
                                "text": "Replace current coach assignments?", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/modal/confirm/lbl", "name": null, "type": "SIText",
                                "text": "Confirm", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["si-visible-primary"], "classes": []
                            }
                        ])
                    } else if kind == Some("SIText") && under.is_none() && !st.coaches_open {
                        json!([{
                            "path": "0/tabs/coaches", "name": null, "type": "SIText",
                            "text": "Preparadores", "shown": true, "enabled": true,
                            "children": 0, "ancestors": ["ButtonOrDropdownSwitch", SECONDARY_TABS], "classes": []
                        }])
                    } else if kind == Some("SIButton") && under == Some("0/coaches") {
                        json!([
                            {
                                "path": "0/coaches/tb/auto", "name": "AutoBtn", "type": "SIButton",
                                "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/coaches/tb/clear", "name": "ClearBtn", "type": "SIButton",
                                "shown": true, "enabled": clear_srv.load(Ordering::SeqCst),
                                "children": 1, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/coaches/rows/1/c1/assign", "name": "AssignBtn", "type": "SIButton",
                                "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/coaches/rows/1/c1/unassign", "name": "UnassignBtn", "type": "SIButton",
                                "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": []
                            }
                        ])
                    } else if kind == Some("SIText")
                        && under.is_some_and(|u| u.starts_with("0/coaches/tb/"))
                    {
                        let txt = if under == Some("0/coaches/tb/auto") {
                            "Assistant Assign"
                        } else {
                            "Clear Coaches"
                        };
                        json!([{
                            "path": format!("{}/lbl", under.unwrap()), "name": null, "type": "SIText",
                            "text": txt, "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIText") && under == Some("0/coaches") {
                        json!([
                            {
                                "path": "0/coaches/rows/0/name/primary-text", "name": "primary-text",
                                "type": "SIText", "text": "João Tralhão", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["staff-name-button-template"], "classes": []
                            },
                            {
                                "path": "0/coaches/rows/1/name/primary-text", "name": "primary-text",
                                "type": "SIText", "text": "Nuno Gomes", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["staff-name-button-template"], "classes": []
                            }
                        ])
                    } else if kind == Some("Toggle") && under == Some("0/coaches") {
                        json!([
                            {
                                "path": "0/coaches/rows/0/c0/t", "name": null, "type": "Toggle",
                                "value": if st.assigned[0][0] { "true" } else { "false" },
                                "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/coaches/rows/0/c1/t", "name": null, "type": "Toggle",
                                "value": if st.assigned[0][1] { "true" } else { "false" },
                                "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/coaches/rows/1/c0/t", "name": null, "type": "Toggle",
                                "value": if st.assigned[1][0] { "true" } else { "false" },
                                "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/coaches/rows/1/c1/t", "name": null, "type": "Toggle",
                                "value": if st.assigned[1][1] { "true" } else { "false" },
                                "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": []
                            }
                        ])
                    } else {
                        json!([])
                    };
                    json!({ "matches": matches })
                }
                "ui_bindings" => {
                    if req.get("subtabs") == Some(&json!(true)) {
                        json!({
                            "items": [],
                            "subtabs": [{ "parent": null, "label": "Preparadores", "action": "CoachAssignments" }]
                        })
                    } else if let Some(filter) = req.get("filter").and_then(Value::as_str) {
                        let records = match filter {
                            "CoachAssignmentReference" => json!([
                                { "path": "Training.CoachAssignmentReference.0", "record": { "CoachName": "João Tralhão", "JobTitle": "Assistant Manager" } },
                                { "path": "Training.CoachAssignmentReference.1", "record": { "CoachName": "Nuno Gomes", "JobTitle": "Coach" } }
                            ]),
                            "TrainingCategoryCoachRatingsReference" => json!([
                                { "path": "Training.TrainingCategoryCoachRatingsReference.0", "record": { "CategoryName": "Attacking", "Rating": 4.5 } },
                                { "path": "Training.TrainingCategoryCoachRatingsReference.1", "record": { "CategoryName": "Defending", "Rating": 3.5 } }
                            ]),
                            "TrainingCategoryWorkloadsReference" => json!([
                                { "path": "Training.TrainingCategoryWorkloadsReference.0", "record": { "CategoryName": "Attacking", "Workload": "Light" } },
                                { "path": "Training.TrainingCategoryWorkloadsReference.1", "record": { "CategoryName": "Defending", "Workload": "Heavy" } }
                            ]),
                            _ => json!([]),
                        };
                        json!({ "items": [], "records": records })
                    } else {
                        json!({
                            "items": [
                                {
                                    "path": "0/coaches/tb/auto",
                                    "events": [{ "type": "EventToPluginContext", "event_name": EVENT_ASSISTANT_ASSIGN }]
                                },
                                {
                                    "path": "0/coaches/tb/clear",
                                    "events": [{ "type": "EventToPluginContext", "event_name": EVENT_CLEAR_COACHES }]
                                },
                                {
                                    "path": "0/coaches/rows/1/c1/assign",
                                    "events": [{ "type": "EventToPluginContext", "event_name": EVENT_ASSIGN_COACH }]
                                },
                                {
                                    "path": "0/coaches/rows/1/c1/unassign",
                                    "events": [{ "type": "EventToPluginContext", "event_name": EVENT_UNASSIGN_COACH }]
                                }
                            ]
                        })
                    }
                }
                "ui_press" => {
                    let p = req["path"].as_str().unwrap().to_owned();
                    st.pressed.push(p.clone());
                    match p.as_str() {
                        "0/tabs/coaches" => st.coaches_open = true,
                        "0/coaches/rows/0/c1/t" => st.assigned[0][1] = !st.assigned[0][1],
                        "0/coaches/rows/1/c1/assign" => st.assigned[1][1] = true,
                        "0/coaches/rows/1/c1/unassign" => st.assigned[1][1] = false,
                        "0/coaches/tb/auto" => st.modal_open = true,
                        "0/modal/confirm" | "0/modal/confirm/lbl" => {
                            st.modal_open = false;
                            st.assigned = [[true, false], [false, true]];
                        }
                        other => panic!("unexpected press {other}"),
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id, "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Read opens the Coaches tab and reads coaches, categories, and available_actions.
        let read = training_coaches_manage(&json!({})).unwrap();
        assert_eq!(read["action"], json!("read"));
        assert_eq!(read["confirmed"], json!(false));
        assert_eq!(read["changed"], json!(false));
        assert_eq!(read["coaches"][0]["name"], json!("João Tralhão"));
        assert_eq!(read["categories"][0]["name"], json!("Attacking"));
        assert_eq!(read["categories"][1]["workload"], json!("Heavy"));
        assert!(read["available_actions"].as_array().unwrap().len() >= 2);
        // Only the tab navigation press occurred, nothing mutating.
        assert_eq!(state.lock().unwrap().pressed, vec!["0/tabs/coaches"]);

        // 2. Dry-run assign does not press anything.
        let dry = training_coaches_manage(&json!({
            "action": "assign",
            "coach": "João Tralhão",
            "category": "Defending",
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(dry["confirmed"], json!(false));
        assert_eq!(dry["changed"], json!(false));
        assert_eq!(dry["ready"], json!(true));
        assert_eq!(state.lock().unwrap().pressed.len(), 1);

        // 3. Disabled clear control is refused cleanly with PreconditionFailed.
        let err =
            training_coaches_manage(&json!({"action": "clear", "confirm": true})).unwrap_err();
        assert_eq!(err.code, Code::PreconditionFailed);

        // 4. Confirmed assign toggles João Tralhão / Defending and reads updated assignments back.
        let assigned = training_coaches_manage(&json!({
            "action": "assign",
            "coach": "joão tralhão",
            "category": "Defending",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(assigned["confirmed"], json!(true));
        assert_eq!(assigned["changed"], json!(true));
        assert_eq!(
            assigned["after"]["coaches"][0]["assigned_categories"],
            json!(["Attacking", "Defending"])
        );

        // 5. Confirmed assistant_assign presses EventFmxAssistantAssignCoaches, confirms modal, and reads back.
        let auto = training_coaches_manage(&json!({
            "action": "assistant_assign",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(auto["confirmed"], json!(true));
        assert_eq!(auto["changed"], json!(true));
        assert_eq!(auto["event"], json!(EVENT_ASSISTANT_ASSIGN));
        assert_eq!(auto["modal"]["title"], json!("Auto Assign Coaches"));
        assert_eq!(
            auto["after"]["coaches"][1]["assigned_categories"],
            json!(["Defending"])
        );
    }

    #[test]
    fn player_training_manage_validates_arguments_before_the_game() {
        let code = |args: Value| player_training_manage(&args).unwrap_err().code;
        assert_eq!(code(json!({})), Code::InvalidArgument);
        assert_eq!(code(json!({"player": "  "})), Code::InvalidArgument);
        assert_eq!(
            code(json!({"player": "João Neves", "action": "bogus"})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"player": "João Neves", "action": "rest", "choice": ""})),
            Code::InvalidArgument
        );
        assert_eq!(
            code(json!({"player": "João Neves", "action": "rest", "choice": false})),
            Code::InvalidArgument
        );
    }

    #[test]
    fn player_training_action_id_resolution_prefers_subtab_bindings_and_falls_back() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use player_training::{
            ACTION_SPECS, PlayerTrainingAction, entry_matches_action, resolve_choice_index,
            resolve_spec_live_labels,
        };

        // 1. Live third-language (German) subtabs override bilingual fallbacks, and dual rest ActionID resolves.
        let server = ScriptedServer::start(move |line| {
            let id = id_of(line);
            json!({
                "id": id,
                "ok": true,
                "result": {
                    "items": [],
                    "subtabs": [
                        {
                            "parent": "Entwicklung",
                            "action": "PersonTrainingNewPosition",
                            "is_valid": true,
                            "items": [{ "Text": "Neue Position trainieren" }]
                        },
                        {
                            "parent": "Entwicklung",
                            "action": "PersonTrainingIntensityRest",
                            "is_valid": true,
                            "items": [{ "Text": "Pause einlegen" }]
                        }
                    ]
                }
            })
            .to_string()
        });
        {
            let _env = BridgeEnv::set(server.addr());
            let pos_spec = ACTION_SPECS
                .iter()
                .find(|s| s.action == PlayerTrainingAction::NewPosition)
                .unwrap();
            let (id, labels) = resolve_spec_live_labels(pos_spec).unwrap();
            assert_eq!(id, Some("PersonTrainingNewPosition"));
            assert_eq!(labels, vec!["Neue Position trainieren"]);
            assert!(entry_matches_action(
                "Neue Position trainieren",
                &labels,
                pos_spec.fallback_labels
            ));

            let rest_spec = ACTION_SPECS
                .iter()
                .find(|s| s.action == PlayerTrainingAction::Rest)
                .unwrap();
            let (rest_id, rest_labels) = resolve_spec_live_labels(rest_spec).unwrap();
            assert_eq!(rest_id, Some("PersonTrainingIntensityRest"));
            assert_eq!(rest_labels, vec!["Pause einlegen"]);
        }

        // 2. Older bridge without ui_bindings falls back cleanly to bilingual labels.
        let old_server = ScriptedServer::start(move |line| {
            let id = id_of(line);
            json!({
                "id": id,
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string()
        });
        {
            let _env = BridgeEnv::set(old_server.addr());
            let trait_spec = ACTION_SPECS
                .iter()
                .find(|s| s.action == PlayerTrainingAction::NewTrait)
                .unwrap();
            let (id, labels) = resolve_spec_live_labels(trait_spec).unwrap();
            assert_eq!(id, None);
            assert!(labels.is_empty());
            assert!(entry_matches_action(
                "Treinar Traço",
                &labels,
                trait_spec.fallback_labels
            ));
            assert!(entry_matches_action(
                "Discuss New Trait",
                &labels,
                trait_spec.fallback_labels
            ));
        }

        // 3. Choice index resolution supports 0-based index, exact, substring, and "Category / Label".
        let opts = vec![
            (None, "1 Dia".to_owned()),
            (None, "1 Semana".to_owned()),
            (
                Some("Movement".to_owned()),
                "Gets Forward Whenever Possible".to_owned(),
            ),
        ];
        assert_eq!(resolve_choice_index(&opts, &json!(1)), Some(1));
        assert_eq!(resolve_choice_index(&opts, &json!("1 semana")), Some(1));
        assert_eq!(resolve_choice_index(&opts, &json!("Gets Forward")), Some(2));
        assert_eq!(
            resolve_choice_index(&opts, &json!("Movement / Gets Forward Whenever Possible")),
            Some(2)
        );
        assert_eq!(resolve_choice_index(&opts, &json!(9)), None);
    }

    #[test]
    fn player_training_manage_read_dry_run_rest_modal_and_trait_quick_chat() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::{Arc, Mutex};

        struct State {
            menu_depth: usize, // 0 = closed, 1 = top tab menu, 2 = rest submenu
            modal_open: bool,
            quick_chat_stage: u8, // 0 = closed, 1 = choices, 2 = exit only
            pressed: Vec<String>,
        }

        let state = Arc::new(Mutex::new(State {
            menu_depth: 0,
            modal_open: false,
            quick_chat_stage: 0,
            pressed: Vec::new(),
        }));

        let st_srv = state.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let mut st = st_srv.lock().unwrap();
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec!["PlayerReport"];
                    if st.modal_open {
                        panels.push(MODAL_DIALOG);
                    }
                    if st.quick_chat_stage > 0 {
                        panels.push("QuickChatDynamicCard");
                    }
                    json!({ "phase": "in_game", "open_panels": panels })
                }
                "ui_bindings" => json!({
                    "items": [],
                    "subtabs": [
                        {
                            "parent": "Desenvolvimento",
                            "action": "PersonRestTrainingSchedule",
                            "is_valid": true,
                            "items": [{ "Text": "Descansar" }]
                        },
                        {
                            "parent": "Desenvolvimento",
                            "action": "PersonTrainingNewPreferredMove",
                            "is_valid": true,
                            "items": [{ "Text": "Discutir Novo Traço" }]
                        },
                        {
                            "parent": "Desenvolvimento",
                            "action": "PersonCancelRestTrainingSchedule",
                            "is_valid": true,
                            "items": [{ "Text": "Cancelar Descanso" }]
                        }
                    ]
                }),
                "ui_find" => {
                    let name = req["name"].as_str();
                    let kind = req["type"].as_str();
                    let under = req["under"].as_str();
                    let matches = if name == Some("PlayerName") {
                        json!([{
                            "path": "0/pr/title/name", "name": "PlayerName", "type": "SIText",
                            "text": "João Neves", "shown": true, "enabled": true,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if name == Some(MENU) {
                        if st.menu_depth > 0 {
                            json!([{
                                "path": "0/float", "name": MENU, "type": "VisualElement",
                                "shown": true, "enabled": true, "children": st.menu_depth,
                                "ancestors": [], "classes": []
                            }])
                        } else {
                            json!([])
                        }
                    } else if name == Some(MODAL_DIALOG) && st.modal_open {
                        json!([{
                            "path": "0/modal", "name": MODAL_DIALOG, "type": "Panel",
                            "shown": true, "enabled": true, "children": 2, "ancestors": [], "classes": []
                        }])
                    } else if name == Some("QuickChatDynamicCard") && st.quick_chat_stage > 0 {
                        json!([{
                            "path": "0/chat", "name": "QuickChatDynamicCard", "type": "Panel",
                            "shown": true, "enabled": true, "children": 2, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIButton") && under == Some("0/modal") {
                        json!([{
                            "path": "0/modal/confirm", "name": "confirm", "type": "SIButton",
                            "shown": true, "enabled": true, "children": 1,
                            "ancestors": ["si-visible-primary"], "classes": []
                        }])
                    } else if kind == Some("SIText") && under == Some("0/modal") {
                        json!([
                            {
                                "path": "0/modal/title", "name": "dialog-title", "type": "SIText",
                                "text": "Descansar Jogador", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/modal/desc", "name": "dialog-description", "type": "SIText",
                                "text": "Confirmar descanso de 1 Semana?", "shown": true, "enabled": true,
                                "children": 0, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/modal/confirm/lbl", "name": null, "type": "SIText",
                                "text": "Confirmar", "shown": true, "enabled": true,
                                "children": 0, "ancestors": ["si-visible-primary"], "classes": []
                            }
                        ])
                    } else if kind == Some("SIText") && under == Some("0/chat") {
                        if st.quick_chat_stage == 1 {
                            json!([
                                {
                                    "path": "0/chat/bl", "name": "text", "type": "SIText",
                                    "text": "Receptivo", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": ["BodyLanguage"], "classes": []
                                },
                                {
                                    "path": "0/chat/b1", "name": "text", "type": "SIText",
                                    "text": "O que tens em mente?", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": ["NPCBubbleFrame"], "classes": []
                                },
                                {
                                    "path": "0/chat/c0", "name": "text", "type": "SIText",
                                    "text": "Quero que tentes passes a rasgar.", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": ["SpeakToMeetingAnswerActionButton"], "classes": []
                                }
                            ])
                        } else {
                            json!([
                                {
                                    "path": "0/chat/b2", "name": "text", "type": "SIText",
                                    "text": "Vou trabalhar nisso!", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": ["NPCBubbleFrame"], "classes": []
                                },
                                {
                                    "path": "0/chat/exit", "name": "text", "type": "SIText",
                                    "text": "Terminar conversa", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": ["StandardButton", "ExitButtonsVisible"], "classes": []
                                }
                            ])
                        }
                    } else if kind == Some("SIText") && under.is_none() {
                        json!([{
                            "path": "0/pr/tabs/dev", "name": null, "type": "SIText",
                            "text": "Desenvolvimento", "shown": true, "enabled": true,
                            "children": 0, "ancestors": ["ButtonOrDropdownSwitch", SECONDARY_TABS], "classes": []
                        }])
                    } else if kind == Some("DropdownRow") && under == Some("0/float/0") {
                        json!([
                            {
                                "path": "0/float/0/r_rest", "name": null, "type": "DropdownRow",
                                "shown": true, "enabled": true, "children": 2, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/float/0/r_trait", "name": null, "type": "DropdownRow",
                                "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/float/0/r_cancel", "name": null, "type": "DropdownRow",
                                "shown": true, "enabled": false, "children": 1, "ancestors": [], "classes": []
                            }
                        ])
                    } else if kind == Some("SIText") && under == Some("0/float/0/r_rest") {
                        json!([{
                            "path": "0/float/0/r_rest/t", "name": null, "type": "SIText",
                            "text": "Descansar", "shown": true, "enabled": true,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if name == Some("ChildDropdown") && under == Some("0/float/0/r_rest") {
                        json!([{
                            "path": "0/float/0/r_rest/dd", "name": "ChildDropdown", "type": "VisualElement",
                            "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIText") && under == Some("0/float/0/r_trait") {
                        json!([{
                            "path": "0/float/0/r_trait/t", "name": null, "type": "SIText",
                            "text": "Discutir Novo Traço", "shown": true, "enabled": true,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIText") && under == Some("0/float/0/r_cancel") {
                        json!([{
                            "path": "0/float/0/r_cancel/t", "name": null, "type": "SIText",
                            "text": "Cancelar Descanso", "shown": true, "enabled": false,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("DropdownRow") && under == Some("0/float/1") {
                        json!([
                            {
                                "path": "0/float/1/opt0", "name": null, "type": "DropdownRow",
                                "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                            },
                            {
                                "path": "0/float/1/opt1", "name": null, "type": "DropdownRow",
                                "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": []
                            }
                        ])
                    } else if kind == Some("SIText") && under == Some("0/float/1/opt0") {
                        json!([{
                            "path": "0/float/1/opt0/t", "name": null, "type": "SIText",
                            "text": "1 Dia", "shown": true, "enabled": true,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else if kind == Some("SIText") && under == Some("0/float/1/opt1") {
                        json!([{
                            "path": "0/float/1/opt1/t", "name": null, "type": "SIText",
                            "text": "1 Semana", "shown": true, "enabled": true,
                            "children": 0, "ancestors": [], "classes": []
                        }])
                    } else {
                        json!([])
                    };
                    json!({ "matches": matches })
                }
                "ui_press" | "ui_hover" => {
                    let p = req["path"].as_str().unwrap().to_owned();
                    st.pressed.push(p.clone());
                    match p.as_str() {
                        "0/pr/tabs/dev" => {
                            st.menu_depth = if st.menu_depth == 0 { 1 } else { 0 };
                        }
                        "0/float/0/r_rest/dd" => st.menu_depth = 2,
                        "0/float/1/opt1/t" => {
                            st.menu_depth = 0;
                            st.modal_open = true;
                        }
                        "0/modal/confirm" | "0/modal/confirm/lbl" => st.modal_open = false,
                        "0/float/0/r_trait/t" => {
                            st.menu_depth = 0;
                            st.quick_chat_stage = 1;
                        }
                        "0/chat/c0" => st.quick_chat_stage = 2,
                        "0/chat/exit" => st.quick_chat_stage = 0,
                        other => panic!("unexpected press {other}"),
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id, "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Read lists available actions + submenu options and closes the floating menu cleanly.
        let read = player_training_manage(&json!({"player": "João Neves"})).unwrap();
        assert_eq!(read["player"], json!("João Neves"));
        assert_eq!(read["action"], json!("read"));
        assert_eq!(read["confirmed"], json!(false));
        assert_eq!(read["changed"], json!(false));
        assert_eq!(read["available_actions"].as_array().unwrap().len(), 3);
        assert_eq!(read["available_actions"][0]["action"], json!("rest"));
        assert_eq!(
            read["available_actions"][0]["options"][1]["label"],
            json!("1 Semana")
        );
        assert_eq!(state.lock().unwrap().menu_depth, 0);

        // 2. Dry-run rest with choice previews without pressing any leaf option.
        let dry = player_training_manage(&json!({
            "player": "João Neves",
            "action": "rest",
            "choice": "1 Semana",
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(dry["confirmed"], json!(false));
        assert_eq!(dry["changed"], json!(false));
        assert_eq!(dry["selected_preview"], json!("1 Semana"));
        assert_eq!(state.lock().unwrap().menu_depth, 0);
        assert!(
            !state
                .lock()
                .unwrap()
                .pressed
                .iter()
                .any(|p| p == "0/float/1/opt1/t")
        );

        // 3. Disabled action (cancel_rest) and unavailable action (coaching_course) fail with PreconditionFailed.
        let disabled_err = player_training_manage(&json!({
            "player": "João Neves",
            "action": "cancel_rest",
            "confirm": true,
        }))
        .unwrap_err();
        assert_eq!(disabled_err.code, Code::PreconditionFailed);

        let missing_err = player_training_manage(&json!({
            "player": "João Neves",
            "action": "coaching_course",
            "confirm": true,
        }))
        .unwrap_err();
        assert_eq!(missing_err.code, Code::PreconditionFailed);

        // 4. Confirmed rest selects "1 Semana" and confirms GenericModalDialog.
        let rested = player_training_manage(&json!({
            "player": "João Neves",
            "action": "rest",
            "choice": "1 Semana",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(rested["confirmed"], json!(true));
        assert_eq!(rested["changed"], json!(true));
        assert_eq!(rested["action_id"], json!("PersonRestTrainingSchedule"));
        assert_eq!(rested["choice"], json!("1 Semana"));
        assert_eq!(rested["dialog_title"], json!("Descansar Jogador"));
        assert_eq!(rested["dialog_confirmed"], json!(true));

        // 5. Confirmed new_trait triggers leaf entry and handles QuickChatDynamicCard cleanly.
        let trait_res = player_training_manage(&json!({
            "player": "João Neves",
            "action": "new_trait",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(trait_res["confirmed"], json!(true));
        assert_eq!(trait_res["changed"], json!(true));
        assert_eq!(
            trait_res["action_id"],
            json!("PersonTrainingNewPreferredMove")
        );
        assert_eq!(trait_res["quick_chat"]["closed"], json!(true));
        assert_eq!(
            trait_res["quick_chat"]["transcript"][0]["spoke"],
            json!("Quero que tentes passes a rasgar.")
        );
        assert_eq!(state.lock().unwrap().quick_chat_stage, 0);
    }
}
