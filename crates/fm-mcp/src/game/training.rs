//! Live training screens composed in Rust on the UI bridge primitives (ADR 0011):
//! - `TrainingIntensityCard` (`TrainingScreen` -> "Intensidade de Treino")
//! - `MentoringCard` (`TrainingScreen` -> "Orientar")

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::labels;
use crate::game::recruitment::same_player;
use crate::game::registration::row_of;
use crate::game::secondary_tabs::open_by_event;
use crate::game::ui::{
    Element, LIST_STEP, LIST_VIEWS, MENU_TRIES, MODAL_TRIES, READ_BACK_TRIES, find, labels,
    matches_any, not_confirmed, panel_closes, panel_open, pause, plain, poll_for, press,
    read_until, scan_list, scroll_of, settled, shown, strip_markup, wait_for, wait_for_panel,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const TRAINING_SCREEN: &str = "TrainingScreen";
const INTENSITY_CARD: &str = "TrainingIntensityCard";
const MENTORING_CARD: &str = "MentoringCard";
const INDIVIDUAL_TOOL: &str = "TeamIndividualTrainingTool";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const INTENSITY_TABS: [&str; 2] = ["intensidade de treino", "training intensity"];
const MENTORING_TABS: [&str; 2] = ["orientar", "mentoring"];
const INDIVIDUAL_TABS: [&str; 2] = ["treino individual", "individual training"];
const SUMMARY_SUBTABS: [&str; 2] = ["resumo", "overview"];
const ASK_ASSISTANT_PREFIXES: [&str; 2] = ["pedir a ", "ask "];
const ASK_ASSISTANT_KEYWORDS: [&str; 2] = ["mentoria", "mentoring"];

/// Open a child card from `TrainingScreen`'s secondary tabs (`TrainingIntensityCard` or
/// `MentoringCard`).
fn open_training_card(card_panel: &str, tab_labels: &[&str]) -> Result<String, ToolError> {
    if !panel_open(card_panel)? && !open_by_event(TRAINING_SCREEN, card_panel)? {
        if !panel_open(TRAINING_SCREEN)? {
            bridge::open_tab(Some(TRAINING_SCREEN))?;
            wait_for_panel(card_panel, TRAINING_SCREEN)?;
            pause();
        }
        let tab = wait_for(card_panel, "the training secondary tab showing", || {
            Ok(shown(json!({"type": "SIText", "limit": 80}))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|l| matches_any(l, tab_labels))
                }))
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
    let card = open_training_card(INTENSITY_CARD, &INTENSITY_TABS)?;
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

    let card = open_training_card(INTENSITY_CARD, &INTENSITY_TABS)?;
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

/// Whether `text` is the mentoring card's "ask the assistant" button in the client's language: it
/// starts with one of the prefixes (a whole word) and names the mentoring.
fn is_ask_assistant(text: &str) -> bool {
    let lower = labels::norm(text);
    labels::localized(&ASK_ASSISTANT_PREFIXES).iter().any(|p| {
        lower
            .strip_prefix(p.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    }) && labels::contains_label(&lower, &ASK_ASSISTANT_KEYWORDS)
}

const CREATE_MENTORING_GROUP: &[&str] = &["criar novo grupo de mentoria"];

fn mentoring_groups(card: &str) -> Result<Vec<String>, ToolError> {
    Ok(
        shown(json!({"type": "SIText", "under": card, "limit": 200}))?
            .iter()
            .filter(|element| element.under("groups-list"))
            .filter_map(plain)
            .collect(),
    )
}

fn create_mentoring_group(card: &str) -> ToolResult {
    let before = mentoring_groups(card)?;
    let create = shown(json!({"type": "SIText", "under": card, "limit": 80}))?
        .into_iter()
        .find(|element| {
            element.enabled
                && plain(element).is_some_and(|text| matches_any(&text, CREATE_MENTORING_GROUP))
        })
        .ok_or_else(|| not_confirmed(MENTORING_CARD, "Create mentoring group is unavailable"))?;
    press(&create)?;
    let group = wait_for(MENTORING_CARD, "a new group listed by the game", || {
        Ok(mentoring_groups(card)?
            .into_iter()
            .find(|name| !before.contains(name)))
    })?;
    Ok(json!({"created": true, "group": group, "members_added": 0}))
}

fn delete_mentoring_group(card: &str, name: &str) -> ToolResult {
    let labels = shown(json!({"type": "SIText", "under": card, "limit": 200}))?;
    let mut matching = labels
        .iter()
        .filter(|element| element.under("groups-list") && plain(element).as_deref() == Some(name));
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
    let card = open_training_card(MENTORING_CARD, &MENTORING_TABS)?;
    if create {
        return create_mentoring_group(&card);
    }

    if let Some(name) = delete {
        return delete_mentoring_group(&card, name);
    }

    let mut asked = None;
    if ask_assistant {
        let btn = shown(json!({"type": "SIText", "under": card, "limit": 80}))?
            .into_iter()
            .find(|el| plain(el).is_some_and(|text| is_ask_assistant(&text)))
            .ok_or_else(|| {
                not_confirmed(
                    MENTORING_CARD,
                    "MentoringCard shows no ask-assistant button to assign mentoring groups",
                )
            })?;
        let label = plain(&btn).unwrap_or_default();
        press(&btn)?;
        pause();
        pause();
        asked = Some(label);
    }

    let raw = shown(json!({"type": "SIText", "under": card, "limit": 120}))?;
    let texts: Vec<String> = raw.into_iter().filter_map(|el| plain(&el)).collect();
    let empty_notice = texts.iter().any(|t| {
        labels::contains_label(t, &["não tens grupos de mentoria", "no mentoring groups"])
    });
    let actions: Vec<String> = texts
        .iter()
        .filter(|t| {
            labels::contains_label(t, &["criar novo grupo", "create new mentoring"])
                || is_ask_assistant(t)
        })
        .cloned()
        .collect();

    Ok(json!({
        "asked_assistant": asked,
        "has_groups": !empty_notice,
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

/// The editor's player rows as the table builds them (about sixteen at a time).
fn read_mentoring_rows(card: &str) -> Result<Vec<MentoringRow>, ToolError> {
    let cells = shown(json!({"type": "SelectionCell", "under": card, "limit": 60}))?;
    let toggles = shown(json!({"type": "Toggle", "under": card, "limit": 60}))?;
    let names = shown(json!({"name": "primary-text", "under": card, "limit": 60}))?;
    Ok(mentoring_rows(&cells, &toggles, &names))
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
    let mut matching = labels
        .iter()
        .filter(|el| el.under("groups-list") && plain(el).as_deref() == Some(name));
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

    let card = open_training_card(MENTORING_CARD, &MENTORING_TABS)?;
    // An editor left open (create_empty_group opens one) belongs to whichever group it edits;
    // Cancel keeps that group as it was.
    if editor_open(&card)? && !cancel_editor(&card)? {
        return Err(not_confirmed(
            MENTORING_CARD,
            "the open group editor did not close on Cancel",
        ));
    }
    edit_mentoring_group(&card, group)?;
    let rows = read_mentoring_rows(&card)?;
    let before = selected_names(&rows);
    let missing: Vec<&String> = players
        .iter()
        .filter(|want| !rows.iter().any(|row| same_player(&row.name, want)))
        .collect();
    if !missing.is_empty() {
        let shown: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        let closed = cancel_editor(&card)?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the group editor does not show {missing:?}"),
            "The editor's table builds only the rows it shows (about sixteen); pass players it lists. Nothing was changed.",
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
    for row in rows.iter().filter(|row| row.selected) {
        if !players.iter().any(|want| same_player(&row.name, want)) {
            bridge::ui_toggle_row(&row.cell, None)?;
            pause();
        }
    }
    for want in &players {
        let row = read_mentoring_rows(&card)?
            .into_iter()
            .find(|row| same_player(&row.name, want));
        if let Some(row) = row.filter(|row| !row.selected) {
            bridge::ui_toggle_row(&row.cell, None)?;
            pause();
        }
    }
    let (held, rows) = read_until(
        READ_BACK_TRIES,
        || read_mentoring_rows(&card),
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
    let confirm_button = editor_button(&card, "ConfirmButton")?
        .filter(|button| button.enabled)
        .ok_or_else(|| not_confirmed(MENTORING_CARD, "Confirm is disabled in the group editor"))?;
    press(&confirm_button)?;
    if !read_until(MENU_TRIES, || editor_open(&card), |open| !open)?.0 {
        return Err(not_confirmed(
            MENTORING_CARD,
            "the group editor stayed open after Confirm",
        ));
    }
    // Read back: open the editor again, read its selection and leave with Cancel.
    edit_mentoring_group(&card, group)?;
    let after = selected_names(&read_mentoring_rows(&card)?);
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

/// Open `TeamIndividualTrainingTool` on its "Resumo" / "Overview" tab and return `(card, scroll)`.
fn open_individual_summary() -> Result<(String, String), ToolError> {
    let card = open_training_card(INDIVIDUAL_TOOL, &INDIVIDUAL_TABS)?;
    if let Some(tab) =
        shown(json!({"name": "navigation-tab-title-text", "under": card, "limit": 10}))?
            .into_iter()
            .find(|el| {
                plain(el)
                    .as_deref()
                    .is_some_and(|l| matches_any(l, &SUMMARY_SUBTABS))
            })
    {
        press(&tab)?;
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

/// The `game_training_schedule_set` tool: open an editable future week in
/// `TrainingSessionSelectCard` (from `TrainingScreen` -> `TrainingOverviewCalendar`), read its
/// editable session slots and categories (when `session` is omitted), or assign `session` (and
/// optional `category`) to a slot (`slot_index`, 0-based among editable slots in the week, default
/// 0) and confirm by reading the slot back.
pub fn training_schedule_set(arguments: &Value) -> ToolResult {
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
    let slot_index = arguments
        .get("slot_index")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;

    let card = open_session_card()?;

    // The card binds in stages; a slot path read before it settles no longer resolves.
    let slots = settled(READ_BACK_TRIES, || read_card_session_names(&card))?;
    if slots.is_empty() {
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
        return Ok(json!({
            "confirmed": false,
            "editable_slots_count": slots_out.len(),
            "slots": slots_out,
            "visible_sessions": visible_options,
            "note": "Pass `session` (and optionally `category` and `slot_index`) to change a training session.",
        }));
    };

    if slot_index >= slots.len() {
        return Err(ToolError::invalid(
            format!("slot_index {slot_index} out of range (0..{})", slots.len()),
            "Call game_training_schedule_set with no arguments to see editable slots.",
        ));
    }
    let (before_name, target_btn) = slots[slot_index].clone();
    press(&target_btn)?;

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
    if let Some(close_btn) = find(json!({ "type": "SIButton", "under": card, "limit": 10 }))?
        .into_iter()
        .find(|b| b.shown && b.under("close-button"))
    {
        let _ = press(&close_btn);
        pause();
    }

    Ok(json!({
        "confirmed": confirmed,
        "slot_index": slot_index,
        "category": matched_category,
        "session": matched_session,
        "before": before_name,
        "after": after_name,
        "changed": after_name != before_name,
    }))
}

#[cfg(test)]
mod tests {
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
}
