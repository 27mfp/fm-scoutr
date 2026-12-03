//! Set-piece routines: the Bolas Paradas screen's routines ("Jogada N") and the instruction each
//! routine gives every slot (A1-A4 in the box, C1-C2 creators, D1-D3 defensive recoverers).
//!
//! Each slot's instruction is a dropdown in its category; the defensive recoverers carry a second
//! dropdown, the instruction they fall back to. The rows sit some 70 levels deep, past `ui_find`'s
//! depth from the root, so they are searched under `SetPieceInstructions`.

use serde_json::{Value, json};

use crate::game::club::wait_for_modal_and_handle;
use crate::game::tactics::{open_set_pieces_tool, set_pieces_manage};
use crate::game::ui::{
    Element, MENU_TRIES, READ_BACK_TRIES, find, not_confirmed, plain, poll_for, press, read_until,
    shown,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const INSTRUCTIONS: &str = "SetPieceInstructions";
const ROUTINES: &str = "SetPieceRoutine";
const MENU: &str = "FloatingElement";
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

/// Open the dropdown whose label sits at `label_path`, choose `want` from its menu, and return
/// the options it offered.
fn choose(label_path: &str, want: &str, current: &str) -> Result<(bool, Vec<String>), ToolError> {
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
    match pick {
        Some((_, el)) => {
            press(el)?;
            Ok((true, labels))
        }
        None => {
            // Close the menu by choosing what the row already holds.
            if let Some((_, el)) = options.iter().find(|(t, _)| t == current) {
                press(el)?;
            }
            Ok((false, labels))
        }
    }
}

/// Open the dropdown named `menu` under the tool, press the entry labelled one of `labels`, and
/// accept the dialog it raises, if any.
fn run_menu_entry(tool: &str, menu: &str, labels: &[&str]) -> Result<(), ToolError> {
    let dropdown = find(json!({ "name": menu, "under": tool, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .ok_or_else(|| not_confirmed(STEP, format!("the screen shows no {menu}")))?;
    press(&dropdown)?;
    let entry = poll_for(MENU_TRIES, || {
        let Some(host) = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        else {
            return Ok(None);
        };
        Ok(
            shown(json!({ "type": "SIText", "under": host.path, "limit": 40 }))?
                .into_iter()
                .find(|el| {
                    plain(el).is_some_and(|t| labels.iter().any(|l| t.eq_ignore_ascii_case(l)))
                }),
        )
    })?
    .ok_or_else(|| not_confirmed(STEP, format!("{menu} offers none of {labels:?}")))?;
    if !entry.enabled {
        press(&dropdown)?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{labels:?} is disabled here"),
            "The game allows it only in some states, e.g. removing needs more than one routine.",
        ));
    }
    press(&entry)?;
    wait_for_modal_and_handle(true)?;
    Ok(())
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
            "duplicate" => run_menu_entry(
                &tool,
                ADD_MENU,
                &["Duplicar rotina actual", "Duplicate Current Routine"],
            )?,
            "remove" => run_menu_entry(&tool, ROUTINE_MENU, &["Remover Jogada", "Remove Routine"])?,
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
        let (picked, options) = choose(&path, want, &current)?;
        if !picked {
            return Err(ToolError::new(
                Code::InvalidArgument,
                Backend::GameBridge,
                format!("{want:?} is not an option for slot {}", slot.code),
                "Pass one of the listed options.",
            )
            .with_details(json!({ "options": options })));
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
    Ok(json!({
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
}
