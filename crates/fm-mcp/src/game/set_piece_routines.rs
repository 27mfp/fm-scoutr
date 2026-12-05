//! Set-piece routines: the Bolas Paradas screen's routines ("Jogada N") and the instruction each
//! routine gives every slot (A1-A4 in the box, C1-C2 creators, D1-D3 defensive recoverers).
//!
//! Each slot's instruction is a dropdown in its category; the defensive recoverers carry a second
//! dropdown, the instruction they fall back to. The rows sit some 70 levels deep, past `ui_find`'s
//! depth from the root, so they are searched under `SetPieceInstructions`.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::club::wait_for_modal_and_handle;
use crate::game::tactics::{
    open_set_pieces_tool, refuse_delegated_set_pieces, set_pieces_manage, set_preview,
};
use crate::game::ui::{
    Element, MENU_TRIES, READ_BACK_TRIES, find, not_confirmed, parent, plain, poll_for, press,
    read_until, shown, strip_markup,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const INSTRUCTIONS: &str = "SetPieceInstructions";
const ROUTINES: &str = "SetPieceRoutine";
const MENU: &str = "FloatingElement";
const SIDE_HOST: &str = "Left-Right";
const STEP: &str = "set-piece routine";
/// The "+" next to the routines: create or duplicate a routine.
const ADD_MENU: &str = "SIDropdown_AddPlan";
/// The routine picker's menu: remove, reset, save and load routines.
const ROUTINE_MENU: &str = "SIDropdown_SelectRoutine";

/// One slot's row: its code, its instruction and, for a defensive recoverer, the instruction it
/// falls back to, with the dropdowns that set them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Slot {
    pub(crate) code: String,
    pub(crate) area: Option<String>,
    pub(crate) category: Option<String>,
    pub(crate) instruction: String,
    pub(crate) secondary: Option<String>,
    instruction_path: String,
    secondary_path: Option<String>,
}

/// Parse the instructions block's shown texts, in tree order, into its slots.
pub(crate) fn parse_slots(texts: &[Element]) -> Vec<Slot> {
    let mut slots: Vec<Slot> = Vec::new();
    let mut area = None;
    let mut category = None;
    let mut pending: Option<(String, String)> = None;
    for el in texts {
        let Some(text) = plain(el) else { continue };
        let name = el.name.as_deref();
        if el.under("ContainerHorizontal") {
            area = Some(text);
        } else if name == Some("primary-text") && el.under("OpenCardButton") {
            category = Some(text);
        } else if name == Some("label") && el.under("dropdown-base-regular-label") {
            pending = Some((text, el.path.clone()));
        } else if name == Some("tk-txt") {
            if let Some((instruction, path)) = pending.take() {
                slots.push(Slot {
                    code: text,
                    area: area.clone(),
                    category: category.clone(),
                    instruction,
                    secondary: None,
                    instruction_path: path,
                    secondary_path: None,
                });
            }
        } else if el.under("dropdown-secondary") {
            if let Some(slot) = slots.last_mut() {
                slot.secondary = Some(text);
                slot.secondary_path = Some(el.path.clone());
            }
        }
    }
    slots
}

fn instructions_root() -> Result<String, ToolError> {
    find(json!({ "name": INSTRUCTIONS, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(STEP, "the Bolas Paradas screen shows no instructions"))
}

fn read_slots(root: &str) -> Result<Vec<Slot>, ToolError> {
    Ok(parse_slots(&shown(
        json!({ "type": "SIText", "under": root, "limit": 150 }),
    )?))
}

/// Press a category header ("Criadores", "Ameaças aéreas"…), which opens the popup ranking the
/// squad for each category (`SetPieceInstructionPopupCard`).
pub(crate) fn press_category_header() -> Result<(), ToolError> {
    let root = instructions_root()?;
    let header = shown(json!({ "type": "SIText", "under": root, "limit": 150 }))?
        .into_iter()
        .find(|el| el.under("OpenCardButton"))
        .ok_or_else(|| not_confirmed(STEP, "the instructions show no category header to open"))?;
    press(&header)?;
    Ok(())
}

/// Whether `SetPieceInstructions` currently shows any category header (`OpenCardButton`).
/// Throw-ins lay their screen out without A/C/D category headers; corners and free kicks show them.
pub(crate) fn has_category_headers() -> Result<bool, ToolError> {
    let Some(root) = find(json!({ "name": INSTRUCTIONS, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .map(|el| el.path)
    else {
        return Ok(false);
    };
    Ok(
        shown(json!({ "type": "SIText", "under": root, "limit": 150 }))?
            .into_iter()
            .any(|el| el.under("OpenCardButton")),
    )
}

/// Read the active set-piece routine record (`SetPieceType`, `SetPieceSide`, `SetPieceScenario`,
/// `SetPieceTaker`, `SetPieceRoutineName`...) from live `ui_bindings` (#85).
/// Returns `Ok(None)` on an older bridge that predates `ui_bindings` or when no routine is bound.
pub(crate) fn read_routine_binding() -> Result<Option<Value>, ToolError> {
    let Some(reply) = bridge::ui_bound_records(Some("Routine"), &["SetPieceSide"])? else {
        return Ok(None);
    };
    Ok(reply
        .get("records")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .filter_map(|row| row.get("record"))
                .find(|rec| rec.get("SetPieceSide").is_some())
                .cloned()
        }))
}

/// Decode the active side (`"left"` or `"right"`) from a routine binding record's `SetPieceSide`.
/// Verified live in FM 27 on 2026-12-05: `0` = Left (`Esquerdo`), `1` = Right (`Direito`).
pub(crate) fn parse_side(record: &Value) -> Option<&'static str> {
    match record.get("SetPieceSide").and_then(Value::as_i64) {
        Some(0) => Some("left"),
        Some(1) => Some("right"),
        _ => None,
    }
}

fn normalize_side(raw: &str) -> Result<&'static str, ToolError> {
    match raw.trim().to_lowercase().as_str() {
        "left" | "esquerdo" | "esquerda" => Ok("left"),
        "right" | "direito" | "direita" => Ok("right"),
        other => Err(ToolError::invalid(
            format!("unknown side {other:?}"),
            "Pass side as \"left\" or \"right\".",
        )),
    }
}

/// Read the active preview side (`"left"` or `"right"`) from the routine's live binding.
fn current_side() -> Result<Option<&'static str>, ToolError> {
    Ok(read_routine_binding()?.as_ref().and_then(parse_side))
}

/// Switch the pitch/preview side (`Esquerdo` / `Direito` / `Left` / `Right`) via the two
/// `SIButton`s under `Left-Right` (`[0]` = left, `[1]` = right) and confirm via `SetPieceSide`.
fn set_preview_side(tool: &str, want: &'static str) -> Result<&'static str, ToolError> {
    let Some(now) = current_side()? else {
        return Err(not_confirmed(
            STEP,
            "cannot read active side (SetPieceSide) from ui_bindings; ensure the current FmAgent.dll is installed",
        ));
    };
    if now == want {
        return Ok(now);
    }
    let buttons: Vec<Element> = shown(json!({ "type": "SIButton", "under": tool, "limit": 80 }))?
        .into_iter()
        .filter(|el| el.under(SIDE_HOST))
        .collect();
    let idx = usize::from(want == "right");
    let Some(btn) = buttons.get(idx) else {
        return Err(not_confirmed(
            STEP,
            format!("the set-piece screen shows no {want} side button under {SIDE_HOST}"),
        ));
    };
    if !btn.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the {want} side button is disabled here"),
            "Some set pieces do not allow switching side.",
        ));
    }
    press(btn)?;
    let (confirmed, after) = read_until(READ_BACK_TRIES, current_side, |s| *s == Some(want))?;
    if !confirmed {
        return Err(not_confirmed(
            STEP,
            format!("pressed {want} side button but SetPieceSide read {after:?}"),
        ));
    }
    Ok(want)
}

/// Slots (other than `slot_code`) currently holding `label` as either their primary or secondary
/// instruction, so `Choice::Disabled` reports accurate `held_by` for both primary and fallback
/// dropdowns (#85).
fn disabled_holders<'a>(slots: &'a [Slot], slot_code: &str, label: &str) -> Vec<&'a str> {
    slots
        .iter()
        .filter(|s| {
            s.code != slot_code && (s.instruction == label || s.secondary.as_deref() == Some(label))
        })
        .map(|s| s.code.as_str())
        .collect()
}

/// The routine bar: one numbered toggle button per routine ("1", "2"…), and the current
/// routine's label ("Jogada 2").
fn routine_bar(tool: &str) -> Result<(Vec<(String, Element)>, Option<String>), ToolError> {
    let Some(bar) = find(json!({ "name": ROUTINES, "under": tool, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        return Ok((Vec::new(), None));
    };
    let texts = shown(json!({ "type": "SIText", "under": bar.path, "limit": 60 }))?;
    let toggle = |el: &Element| {
        el.ancestors
            .iter()
            .any(|a| a.starts_with("buttons-hero-toggle-buttons"))
    };
    let numbers = texts
        .iter()
        .filter(|el| toggle(el))
        .filter_map(|el| plain(el).map(|t| (t, el.clone())))
        .filter(|(t, _)| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
        .collect();
    let current = texts
        .iter()
        .filter(|el| el.under("frame"))
        .filter_map(plain)
        .find(|t| t.chars().any(char::is_alphabetic) && t.chars().any(|c| c.is_ascii_digit()));
    Ok((numbers, current))
}

fn slot_json(slot: &Slot) -> Value {
    json!({
        "slot": slot.code,
        "area": slot.area,
        "category": slot.category,
        "instruction": slot.instruction,
        "secondary": slot.secondary,
    })
}

/// What became of a choice in a slot's menu.
#[derive(Debug, PartialEq)]
enum Choice {
    Picked,
    /// No option matched.
    Missing,
    /// The option is greyed out: another slot already holds an instruction only one may hold.
    Disabled(String),
}

/// Open the dropdown whose label sits at `label_path`, choose `want` from its menu, and return
/// the options it offered. A greyed-out option is not pressed; the menu is closed instead.
fn choose(label_path: &str, want: &str, current: &str) -> Result<(Choice, Vec<String>), ToolError> {
    let label = Element::parse(&json!({ "path": label_path, "shown": true }));
    press(&label)?;
    let options = poll_for(MENU_TRIES, || {
        let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        else {
            return Ok(None);
        };
        let options: Vec<(String, Element)> =
            shown(json!({ "type": "SIText", "under": menu.path, "limit": 60 }))?
                .into_iter()
                .filter_map(|el| plain(&el).map(|t| (t, el)))
                .collect();
        Ok((!options.is_empty()).then_some(options))
    })?
    .ok_or_else(|| not_confirmed(STEP, "the instruction's dropdown did not open"))?;
    let labels: Vec<String> = options.iter().map(|(t, _)| t.clone()).collect();
    let lower = want.trim().to_lowercase();
    let pick = options
        .iter()
        .find(|(t, _)| t.to_lowercase() == lower)
        .or_else(|| {
            options
                .iter()
                .find(|(t, _)| t.to_lowercase().contains(&lower))
        });
    if let Some((_, el)) = pick.filter(|(_, el)| el.enabled) {
        press(el)?;
        return Ok((Choice::Picked, labels));
    }
    // Close the menu by choosing what the row already holds.
    if let Some((_, el)) = options.iter().find(|(t, _)| t == current) {
        press(el)?;
    }
    let choice = match pick {
        Some((t, _)) => Choice::Disabled(t.clone()),
        None => Choice::Missing,
    };
    Ok((choice, labels))
}

/// The players the starting-eleven preview shows, each with the instruction it gives them.
fn preview_players(tool: &str) -> Result<Vec<Value>, ToolError> {
    let names = shown(json!({ "name": "PlayerName", "under": tool, "limit": 30 }))?;
    let fields = |name: &str| shown(json!({ "name": name, "under": tool, "limit": 30 }));
    let (instructions, positions, numbers) = (
        fields("SetPieceInstruction")?,
        fields("ActualPosition")?,
        fields("Number")?,
    );
    Ok(names
        .iter()
        .filter_map(|name| {
            let player = plain(name).filter(|t| !t.is_empty())?;
            // The player's card is two levels above the name.
            let card = parent(parent(&name.path)).to_string();
            let inside = |els: &[Element]| {
                els.iter()
                    .find(|el| el.path.starts_with(&format!("{card}/")))
                    .and_then(plain)
            };
            Some(json!({
                "player": player,
                "number": inside(&numbers),
                "position": inside(&positions),
                "instruction": inside(&instructions),
            }))
        })
        .collect())
}

/// The taker the preview shows beside the players.
fn preview_taker(tool: &str) -> Result<Option<String>, ToolError> {
    Ok(
        shown(json!({ "type": "SIText", "under": tool, "limit": 400 }))?
            .into_iter()
            .filter(|el| el.under("SetPieceTakerPreviewVisible"))
            .find(|el| el.text.as_deref().is_some_and(|t| t.contains("<link")))
            .and_then(|el| el.text.as_deref().map(strip_markup)),
    )
}

/// Turn the starting-eleven preview on, read who plays each instruction, and turn it off again
/// whatever the read gave.
fn read_preview(tool: &str) -> Result<Value, ToolError> {
    set_preview(tool, true)?;
    let read = read_until(
        READ_BACK_TRIES,
        || preview_players(tool),
        |players: &Vec<Value>| !players.is_empty(),
    )
    .and_then(|(_, players)| Ok((players, preview_taker(tool)?)));
    let off = set_preview(tool, false);
    let (players, taker) = read?;
    off?;
    if players.is_empty() {
        return Err(not_confirmed(
            STEP,
            "the starting-eleven preview showed no players",
        ));
    }
    Ok(json!({ "players": players, "taker": taker }))
}

/// The open menu's active level path (`FloatingElement/<last child>`).
fn active_menu_level(host: &Element) -> String {
    format!("{}/{}", host.path, host.children.saturating_sub(1))
}

/// The `SIText` of the non-submenu row in `SIDropdown_AddPlan` (Duplicate Current Routine):
/// the `DropdownRow` that does not contain a `ChildDropdown` submenu toggle.
fn duplicate_row_text<'a>(
    rows: &[Element],
    folders: &[Element],
    texts: &'a [Element],
) -> Option<&'a Element> {
    let row = rows
        .iter()
        .find(|row| !folders.iter().any(|folder| row.contains(folder)))?;
    texts.iter().find(|text| row.contains(text))
}

/// The `SIText` of the first row in `SIDropdown_SelectRoutine` (Remove Routine, fixed slot 0).
fn remove_row_text<'a>(rows: &[Element], texts: &'a [Element]) -> Option<&'a Element> {
    let first = rows.first()?;
    texts.iter().find(|text| first.contains(text))
}

/// Open the dropdown named `menu` under `tool`, pick the entry selected by `pick` from the
/// active `FloatingElement` level, check it is enabled, press it and accept any confirmation modal.
fn run_structural_menu_entry(
    tool: &str,
    menu: &str,
    action_name: &str,
    pick: impl Fn(&str) -> Result<Option<Element>, ToolError>,
) -> Result<(), ToolError> {
    let dropdown = find(json!({ "name": menu, "under": tool, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .ok_or_else(|| not_confirmed(STEP, format!("the screen shows no {menu}")))?;
    press(&dropdown)?;
    let entry = poll_for(MENU_TRIES, || {
        let Some(host) = open_menu()? else {
            return Ok(None);
        };
        pick(&active_menu_level(&host))
    })?
    .ok_or_else(|| not_confirmed(STEP, format!("{menu} offers no {action_name} row")))?;
    if !entry.enabled {
        press(&dropdown)?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{action_name} is disabled here"),
            "The game allows it only in some states, e.g. removing needs more than one routine.",
        ));
    }
    press(&entry)?;
    wait_for_modal_and_handle(true)?;
    Ok(())
}

/// Duplicate the current routine via the non-submenu row of `SIDropdown_AddPlan`.
fn duplicate_routine(tool: &str) -> Result<(), ToolError> {
    run_structural_menu_entry(tool, ADD_MENU, "duplicate routine", |level| {
        let rows = shown(json!({ "type": "DropdownRow", "under": level, "limit": 20 }))?;
        if rows.is_empty() {
            return Ok(None);
        }
        let folders = shown(json!({ "name": "ChildDropdown", "under": level, "limit": 10 }))?;
        let texts = shown(json!({ "type": "SIText", "under": level, "limit": 40 }))?;
        Ok(duplicate_row_text(&rows, &folders, &texts).cloned())
    })
}

/// Remove the current routine via row 0 of `SIDropdown_SelectRoutine`.
fn remove_routine(tool: &str) -> Result<(), ToolError> {
    run_structural_menu_entry(tool, ROUTINE_MENU, "remove routine", |level| {
        let rows = shown(json!({ "type": "DropdownRow", "under": level, "limit": 20 }))?;
        if rows.is_empty() {
            return Ok(None);
        }
        let texts = shown(json!({ "type": "SIText", "under": level, "limit": 40 }))?;
        Ok(remove_row_text(&rows, &texts).cloned())
    })
}

/// Open the "+" menu's "Criar Nova Jogada" submenu and create a routine from `template`.
fn create_from_template(tool: &str, template: &str) -> Result<(), ToolError> {
    let dropdown = find(json!({ "name": ADD_MENU, "under": tool, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .ok_or_else(|| not_confirmed(STEP, "the screen shows no add-routine button"))?;
    press(&dropdown)?;
    let child = poll_for(MENU_TRIES, || {
        let Some(host) = open_menu()? else {
            return Ok(None);
        };
        Ok(
            find(json!({ "name": "ChildDropdown", "under": host.path, "limit": 5 }))?
                .into_iter()
                .find(|el| el.shown),
        )
    })?
    .ok_or_else(|| {
        not_confirmed(
            STEP,
            "the add-routine menu has no Criar Nova Jogada submenu",
        )
    })?;
    press(&child)?;
    let options = poll_for(MENU_TRIES, || {
        let Some(host) = open_menu()? else {
            return Ok(None);
        };
        if host.children < 2 {
            return Ok(None);
        }
        let level = format!("{}/{}", host.path, host.children - 1);
        let options: Vec<(String, Element)> =
            shown(json!({ "type": "SIText", "under": level, "limit": 30 }))?
                .into_iter()
                .filter_map(|el| plain(&el).map(|t| (t, el)))
                .collect();
        Ok((!options.is_empty()).then_some(options))
    })?
    .ok_or_else(|| not_confirmed(STEP, "the Criar Nova Jogada submenu did not open"))?;
    let lower = template.to_lowercase();
    let Some((_, el)) = options
        .iter()
        .find(|(t, _)| t.to_lowercase() == lower)
        .or_else(|| {
            options
                .iter()
                .find(|(t, _)| t.to_lowercase().contains(&lower))
        })
    else {
        press(&dropdown)?;
        return Err(ToolError::invalid(
            format!("no routine template {template:?}"),
            "Pass template as one of the listed options.",
        )
        .with_details(json!({ "templates": options.iter().map(|(t, _)| t).collect::<Vec<_>>() })));
    };
    press(el)?;
    Ok(())
}

fn open_menu() -> Result<Option<Element>, ToolError> {
    Ok(find(json!({ "name": MENU, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown && el.children > 0))
}

/// The `game_set_piece_routine` tool: read the routines and each slot's instruction, select a
/// routine, or set one slot's instruction (or a defensive recoverer's fallback) and read it back.
pub fn set_piece_routine(arguments: &Value) -> ToolResult {
    let want_side = arguments
        .get("side")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(normalize_side)
        .transpose()?;

    // Choose the set piece and scenario first, through the screen's own tool.
    if arguments.get("set_piece_type").is_some() || arguments.get("scenario").is_some() {
        let mut switch = serde_json::Map::new();
        for key in ["set_piece_type", "scenario"] {
            if let Some(value) = arguments.get(key) {
                switch.insert(key.into(), value.clone());
            }
        }
        set_pieces_manage(&Value::Object(switch))?;
    }
    let tool = open_set_pieces_tool()?;
    refuse_delegated_set_pieces(&tool)?;
    if let Some(side) = want_side {
        set_preview_side(&tool, side)?;
    }

    let mut action_done = None;
    if let Some(action) = arguments.get("action").and_then(Value::as_str) {
        let before = routine_bar(&tool)?.0.len();
        match action {
            "create" => {
                let template = arguments
                    .get("template")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        ToolError::invalid(
                            "template is required to create a routine",
                            "Pass template, e.g. \"Primeiro Poste (Efeito Para Fora)\"; a wrong one returns the options.",
                        )
                    })?;
                create_from_template(&tool, template)?;
            }
            "duplicate" => duplicate_routine(&tool)?,
            "remove" => remove_routine(&tool)?,
            other => {
                return Err(ToolError::invalid(
                    format!("unknown action {other:?}"),
                    "Pass action as create, duplicate or remove.",
                ));
            }
        }
        let want = if action == "remove" {
            before.saturating_sub(1)
        } else {
            before + 1
        };
        let (confirmed, after) = read_until(
            READ_BACK_TRIES,
            || Ok(routine_bar(&tool)?.0.len()),
            |n| *n == want,
        )?;
        if !confirmed {
            return Err(not_confirmed(
                STEP,
                format!("{action} left {after} routines, not {want}"),
            ));
        }
        action_done =
            Some(json!({ "action": action, "routines_before": before, "routines_after": after }));
    }

    // Routines are chosen by the numbered toggles beside the routine's label, which answer
    // only a pointer click; the plugin sends none (a synthetic click crashed the game), so the
    // current routine is the one edited: creating or duplicating makes the new one current.
    let root = instructions_root()?;
    let before = read_slots(&root)?;
    let slot_arg = arguments.get("slot").and_then(Value::as_str).map(str::trim);
    let instruction_arg = arguments
        .get("instruction")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let secondary = arguments
        .get("secondary")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut changed = None;
    if let Some(code) = slot_arg {
        let Some(slot) = before
            .iter()
            .find(|s| s.code.eq_ignore_ascii_case(code))
            .cloned()
        else {
            return Err(ToolError::invalid(
                format!("no slot {code:?} in this routine"),
                "Pass slot as one of the listed codes (A1, C1, D1…).",
            )
            .with_details(json!({ "slots": before.iter().map(|s| &s.code).collect::<Vec<_>>() })));
        };
        let Some(want) = instruction_arg else {
            return Err(ToolError::invalid(
                "instruction is required with slot",
                "Pass the instruction's label; a wrong one returns the options.",
            ));
        };
        let path = if secondary {
            slot.secondary_path.clone().ok_or_else(|| {
                ToolError::invalid(
                    format!("slot {} has no fallback instruction", slot.code),
                    "Only defensive recoverers (D slots) carry a second dropdown.",
                )
            })?
        } else {
            slot.instruction_path.clone()
        };
        let current = if secondary {
            slot.secondary.clone().unwrap_or_default()
        } else {
            slot.instruction.clone()
        };
        let (choice, options) = choose(&path, want, &current)?;
        match choice {
            Choice::Picked => {}
            Choice::Missing => {
                return Err(ToolError::new(
                    Code::InvalidArgument,
                    Backend::GameBridge,
                    format!("{want:?} is not an option for slot {}", slot.code),
                    "Pass one of the listed options.",
                )
                .with_details(json!({ "options": options })));
            }
            Choice::Disabled(label) => {
                let holders = disabled_holders(&before, &slot.code, &label);
                let next_step = if holders.is_empty() {
                    "The game does not offer this instruction to this slot now; pass one of the other options."
                } else {
                    "Another slot holds this instruction and only one may: change that slot first."
                };
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    format!("{label:?} is greyed out for slot {}", slot.code),
                    next_step,
                )
                .with_details(json!({ "options": options, "held_by": holders })));
            }
        }
        let lower = want.to_lowercase();
        let (confirmed, after) = read_until(
            READ_BACK_TRIES,
            || read_slots(&root),
            |slots: &Vec<Slot>| {
                slots.iter().any(|s| {
                    s.code == slot.code
                        && if secondary {
                            s.secondary.as_deref()
                        } else {
                            Some(s.instruction.as_str())
                        }
                        .is_some_and(|v| v.to_lowercase().contains(&lower))
                })
            },
        )?;
        if !confirmed {
            return Err(not_confirmed(
                STEP,
                format!(
                    "chose {want:?} for slot {} but the row did not change",
                    slot.code
                ),
            ));
        }
        let now = after.iter().find(|s| s.code == slot.code).map(slot_json);
        changed = Some(json!({ "slot": slot.code, "before": slot_json(&slot), "after": now }));
    }

    let slots = read_slots(&root)?;
    let (numbers, current) = routine_bar(&tool)?;
    let active_side = current_side()?;
    let preview = if arguments
        .get("preview")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        let state = set_pieces_manage(&json!({}))?;
        let mut preview = read_preview(&tool)?;
        preview["set_piece_type"] = state["state"]["set_piece_type"].clone();
        preview["scenario"] = state["state"]["scenario"].clone();
        preview["side"] = json!(active_side);
        Some(preview)
    } else {
        None
    };
    // Throw-ins lay their routine out without the A/C/D rows (live 2026-12-04: no slots, and
    // the preview's players showed no instruction); say so rather than return a bare empty list.
    let note = slots.is_empty().then_some(
        "No instruction rows were read: this set piece's layout (seen with throw-ins) is not supported.",
    );
    Ok(json!({
        "note": note,
        "side": active_side,
        "preview": preview,
        "routines": numbers.into_iter().map(|(n, _)| n).collect::<Vec<_>>(),
        "current_routine": current,
        "slots": slots.iter().map(slot_json).collect::<Vec<_>>(),
        "changed": changed,
        "action": action_done,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(path: &str, name: Option<&str>, content: &str, ancestors: &[&str]) -> Element {
        Element::parse(&json!({
            "path": path,
            "name": name,
            "text": content,
            "shown": true,
            "ancestors": ancestors,
        }))
    }

    #[test]
    fn rows_read_slot_instruction_and_fallback() {
        let texts = vec![
            text("0/1", Some("text"), "Na Área", &["ContainerHorizontal"]),
            text(
                "0/2",
                Some("primary-text"),
                "Ameaças aéreas",
                &["OpenCardButton", "Header"],
            ),
            text(
                "0/3",
                Some("label"),
                "Atacar 1º Poste",
                &["SelectionField", "dropdown-base-regular-label"],
            ),
            text(
                "0/4",
                Some("tk-txt"),
                "A1",
                &["tk-box", "dropdown-container"],
            ),
            text(
                "0/5",
                Some("text"),
                "Fora da Área",
                &["ContainerHorizontal"],
            ),
            text(
                "0/6",
                Some("primary-text"),
                "Recuperadores defensivos",
                &["OpenCardButton"],
            ),
            text(
                "0/7",
                Some("label"),
                "Ficar Atrás se Necessário",
                &["SelectionField", "dropdown-base-regular-label"],
            ),
            text("0/8", Some("tk-txt"), "D1", &["tk-box"]),
            text(
                "0/9",
                Some("text"),
                "Ir à Frente",
                &["BindingExpect", "SelectionField", "dropdown-secondary"],
            ),
        ];
        let slots = parse_slots(&texts);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].code, "A1");
        assert_eq!(slots[0].area.as_deref(), Some("Na Área"));
        assert_eq!(slots[0].category.as_deref(), Some("Ameaças aéreas"));
        assert_eq!(slots[0].instruction, "Atacar 1º Poste");
        assert_eq!(slots[0].secondary, None);
        assert_eq!(slots[1].code, "D1");
        assert_eq!(slots[1].instruction, "Ficar Atrás se Necessário");
        assert_eq!(slots[1].secondary.as_deref(), Some("Ir à Frente"));
        assert_eq!(slots[1].secondary_path.as_deref(), Some("0/9"));
    }

    #[test]
    fn duplicate_and_remove_rows_are_picked_structurally_in_any_language() {
        let row = |path: &str, enabled: bool| {
            Element::parse(&json!({
                "type": "DropdownRow",
                "path": path,
                "shown": true,
                "enabled": enabled
            }))
        };
        let label = |path: &str, content: &str, enabled: bool| {
            Element::parse(&json!({
                "type": "SIText",
                "path": path,
                "name": "text",
                "text": content,
                "shown": true,
                "enabled": enabled
            }))
        };

        // AddPlan menu: row 0 has no ChildDropdown (Duplicate), row 1 has ChildDropdown (Create).
        let add_rows = [row("0/19/0/0", true), row("0/19/0/1", true)];
        let folders = [Element::parse(&json!({
            "type": "SIDropdown",
            "path": "0/19/0/1/3",
            "name": "ChildDropdown",
            "shown": true
        }))];
        let add_texts = [
            label("0/19/0/0/1", "Dupliquer la combinaison actuelle", true),
            label("0/19/0/1/1", "Créer une nouvelle combinaison", true),
        ];
        assert_eq!(
            duplicate_row_text(&add_rows, &folders, &add_texts)
                .unwrap()
                .path,
            "0/19/0/0/1"
        );

        // SelectRoutine menu: row 0 is Remove Routine regardless of text.
        let routine_rows = [row("0/19/0/0", false), row("0/19/0/1", true)];
        let routine_texts = [
            label("0/19/0/0/1", "Supprimer la combinaison", false),
            label("0/19/0/1/1", "Réinitialiser", true),
        ];
        let remove = remove_row_text(&routine_rows, &routine_texts).unwrap();
        assert_eq!(remove.path, "0/19/0/0/1");
        assert!(!remove.enabled);
    }

    #[test]
    fn parse_side_and_normalize_side_handle_both_sides() {
        assert_eq!(parse_side(&json!({ "SetPieceSide": 0 })), Some("left"));
        assert_eq!(parse_side(&json!({ "SetPieceSide": 1 })), Some("right"));
        assert_eq!(parse_side(&json!({ "SetPieceSide": 9 })), None);
        assert_eq!(parse_side(&json!({})), None);

        assert_eq!(normalize_side("left").unwrap(), "left");
        assert_eq!(normalize_side("Esquerdo").unwrap(), "left");
        assert_eq!(normalize_side("right").unwrap(), "right");
        assert_eq!(normalize_side("Direito").unwrap(), "right");
        assert_eq!(
            normalize_side("middle").unwrap_err().code,
            Code::InvalidArgument
        );
    }

    #[test]
    fn disabled_holders_finds_both_primary_and_secondary_holders() {
        let slots = vec![
            Slot {
                code: "C1".into(),
                instruction: "Lurk Outside Area (Near)".into(),
                ..Slot::default()
            },
            Slot {
                code: "D1".into(),
                instruction: "Stay Back If Needed".into(),
                secondary: Some("Go Forward".into()),
                ..Slot::default()
            },
            Slot {
                code: "D3".into(),
                instruction: "Stay Back If Needed".into(),
                secondary: Some("Lurk Outside Area (Centre)".into()),
                ..Slot::default()
            },
        ];
        // D1 asking for C1's primary instruction -> held by C1.
        assert_eq!(
            disabled_holders(&slots, "D1", "Lurk Outside Area (Near)"),
            vec!["C1"]
        );
        // D1 asking for D3's secondary instruction -> held by D3.
        assert_eq!(
            disabled_holders(&slots, "D1", "Lurk Outside Area (Centre)"),
            vec!["D3"]
        );
        // D3 itself is excluded when checking D3.
        assert!(disabled_holders(&slots, "D3", "Lurk Outside Area (Centre)").is_empty());
    }
}
