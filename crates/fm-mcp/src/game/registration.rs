//! Squad registration and squad numbers, composed in Rust on the UI primitives (ADR 0011).
//!
//! A signing's message ("<player> assina pelo Houston") asks for both: "Inscrição do Plantel"
//! opens the `SquadRegistrationCard`, "Atribuir Numeração" the `SquadNumbersTool`. Until a player
//! is registered the team selection marks him "NIn" and leaves him out of the quick pick, and the
//! message keeps its must-respond mark (live 2026-12-01, Houston career: Lloris and Hoyos).
//!
//! Both screens are virtualised tables. A row's path is good only at the scroll offset it was
//! read at: a path kept from one offset and pressed at another reaches whichever player the row
//! is bound to by then (live, a number meant for Lloris went to Matthew Arana). So every write
//! finds its row by name, writes at once, and reads the same row back before it counts.
//!
//! Neither screen commits on its own: each has a confirm button that opens a `GenericModalDialog`
//! ("Enviar lista completa do plantel?", "Enviar a listagem actual de números?"), and nothing is
//! sent until that is answered.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::career::answer_dialog;
use crate::game::recruitment::same_player;
use crate::game::ui::{
    Element, find, labels, not_confirmed, open_panels, pause, press, scroll_of, shown,
    strip_markup, wait_for, wait_for_panel_closed,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// The registration card a signing's "Inscrição do Plantel" opens.
const REGISTRATION: &str = "SquadRegistrationCard";
/// The squad numbers screen a signing's "Atribuir Numeração" opens.
const NUMBERS: &str = "SquadNumbersTool";
/// A row's player name: the `primary-text` of the name button.
const PLAYER_NAME: &str = "primary-text";
const NAME_TEMPLATE: &str = "player-name-button-template";
/// The registration card's confirm button sits under this switch while it can be pressed.
const CAN_CONFIRM: &str = "CanConfirm";
/// The registration card's assistant-pick button sits under this switch while it can be pressed.
const CAN_ASK_ASSISTANT: &str = "CanAskAssistant";
/// The squad numbers screen's confirm label starts so ("Confirmar Numeração do Plantel").
const CONFIRM_LABEL: &str = "confirmar";
/// The squad numbers screen's assistant-assign label starts with one of these.
const ASSISTANT_NUMBERS_LABELS: [&str; 3] = ["pedir a adjunto", "ask assistant", "auto number"];
/// The number a squad numbers row shows: the dropdown's `SIText` named `value`.
const NUMBER_VALUE: &str = "value";
/// The quota lines of the registration card end with one of these ("26/30 Máx.").
const QUOTA_MARKS: [&str; 2] = ["Máx.", "Mín."];
/// The registration card's notice when the window is shut ("Inscrição fechada").
const REGISTRATION_CLOSED: &str = "Inscrição fechada";

/// How far one scroll step moves a table, and how many steps a search takes at most.
const SCROLL_STEP: f64 = 250.0;
const SCROLLS: u32 = 20;

fn panel_open(panel: &str) -> Result<bool, ToolError> {
    Ok(open_panels()?.iter().any(|open| open == panel))
}

fn require_panel(panel: &str, action: &str) -> Result<Element, ToolError> {
    if !panel_open(panel)? {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the {panel} screen is not open"),
            format!(
                "Open it from the signing's message: game_inbox_open_action with action \"{action}\", then retry."
            ),
        ));
    }
    find(json!({ "name": panel }))?
        .into_iter()
        .find(|element| element.name.as_deref() == Some(panel))
        .ok_or_else(|| not_confirmed(panel, format!("the {panel} screen has no element")))
}

/// The row a cell belongs to: the scroll view's content child, then the row index below it.
pub(crate) fn row_of(scroll: &str, cell: &str) -> Option<String> {
    let rest = cell.strip_prefix(&format!("{scroll}/"))?;
    let mut segments = rest.split('/');
    let content = segments.next()?;
    let row = segments.next()?;
    Some(format!("{scroll}/{content}/{row}"))
}

/// The player names the table binds at the current offset, with their rows.
fn named_rows(scroll: &str) -> Result<Vec<(String, String)>, ToolError> {
    Ok(shown(json!({ "name": PLAYER_NAME, "under": scroll }))?
        .into_iter()
        .filter(|text| text.under(NAME_TEMPLATE))
        .filter_map(|text| {
            let name = strip_markup(text.text.as_deref()?);
            (!name.is_empty()).then(|| Some((row_of(scroll, &text.path)?, name)))?
        })
        .collect())
}

/// Scroll the table from the top until a row binds `want`; the table stays at that offset so the
/// row's path is good for the write that follows.
fn locate(scroll: &str, want: &str) -> Result<Option<(String, String)>, ToolError> {
    let max = bridge::ui_set_value(scroll, json!(0))?["max"]
        .as_f64()
        .unwrap_or(0.0);
    let mut offset = 0.0;
    for _ in 0..SCROLLS {
        pause();
        if let Some(found) = named_rows(scroll)?
            .into_iter()
            .find(|(_, name)| same_player(name, want))
        {
            return Ok(Some(found));
        }
        if offset >= max {
            break;
        }
        offset = (offset + SCROLL_STEP).min(max);
        bridge::ui_set_value(scroll, json!(offset))?;
    }
    Ok(None)
}

/// The name the row binds now, to check a write landed on the player it was meant for.
fn row_name(row: &str) -> Result<Option<String>, ToolError> {
    Ok(shown(json!({ "name": PLAYER_NAME, "under": row }))?
        .into_iter()
        .find(|text| text.under(NAME_TEMPLATE))
        .and_then(|text| text.text.as_deref().map(strip_markup)))
}

fn first_of_type(kind: &str, under: &str) -> Result<Option<Element>, ToolError> {
    Ok(shown(json!({ "type": kind, "under": under }))?
        .into_iter()
        .next())
}

fn names_arg(arguments: &Value, key: &str) -> Vec<String> {
    arguments
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

/// Press the registration card's "ask assistant" button (`CanAskAssistant`).
fn ask_assistant_registration(card: &str) -> Result<String, ToolError> {
    let button = shown(json!({ "type": "SIText", "under": card }))?
        .into_iter()
        .find(|text| text.under(CAN_ASK_ASSISTANT))
        .ok_or_else(|| {
            not_confirmed(
                REGISTRATION,
                "the registration card shows no ask-assistant button under CanAskAssistant",
            )
        })?;
    let label = strip_markup(button.text.as_deref().unwrap_or(CAN_ASK_ASSISTANT));
    press(&button)?;
    pause();
    Ok(label)
}

/// Press the squad numbers screen's assistant auto-assign button ("Pedir a adjunto para atribuir").
fn ask_assistant_numbers(screen: &str) -> Result<String, ToolError> {
    let button = shown(json!({ "type": "SIText", "under": screen }))?
        .into_iter()
        .find(|text| {
            let label = strip_markup(text.text.as_deref().unwrap_or_default()).to_lowercase();
            ASSISTANT_NUMBERS_LABELS
                .iter()
                .any(|prefix| label.starts_with(prefix))
                || text.under(CAN_ASK_ASSISTANT)
        })
        .ok_or_else(|| {
            not_confirmed(
                NUMBERS,
                "the squad numbers screen shows no assistant auto-assign button",
            )
        })?;
    let label = strip_markup(button.text.as_deref().unwrap_or_default());
    press(&button)?;
    pause();
    Ok(label)
}

fn not_found(name: &str, panel: &str) -> ToolError {
    ToolError::new(
        Code::NotFound,
        Backend::GameBridge,
        format!("no row of the {panel} table binds {name:?}"),
        "Pass the name as the game shows it (full, or initial and last name).",
    )
}

/// The quota lines of the registration card, as it shows them ("26/30 Máx.").
fn quotas(card: &str) -> Result<Vec<String>, ToolError> {
    let mut lines = Vec::new();
    for mark in QUOTA_MARKS {
        for text in shown(json!({ "type": "SIText", "under": card, "text": mark }))? {
            lines.push(strip_markup(text.text.as_deref().unwrap_or_default()));
        }
    }
    Ok(lines)
}

/// One registration change, as read back from its row.
fn register_one(scroll: &str, name: &str, register: bool) -> Result<Value, ToolError> {
    let (row, shown_name) = locate(scroll, name)?.ok_or_else(|| not_found(name, REGISTRATION))?;
    let checkbox = first_of_type("SICheckBox", &row)?.ok_or_else(|| {
        not_confirmed(REGISTRATION, format!("{shown_name}'s row has no checkbox"))
    })?;
    let before = checkbox.value.as_deref() == Some("true");
    if before == register {
        return Ok(json!({ "name": shown_name, "registered": before, "changed": false }));
    }
    if !checkbox.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{shown_name}'s registration is locked: the card does not let it change"),
            "Leave this player out; a loan or a closed window locks the row.",
        )
        .with_details(json!({ "name": shown_name, "registered": before })));
    }
    press(&checkbox)?;
    pause();
    let now_name = row_name(&row)?;
    let now = first_of_type("SICheckBox", &row)?.and_then(|checkbox| checkbox.value);
    if !now_name
        .as_deref()
        .is_some_and(|now| same_player(now, name))
        || now.as_deref() != Some(if register { "true" } else { "false" })
    {
        return Err(not_confirmed(
            REGISTRATION,
            format!(
                "the registration of {shown_name} was set but the row reads {now_name:?} with {now:?}"
            ),
        ));
    }
    Ok(json!({ "name": shown_name, "registered": register, "changed": true }))
}

/// The `game_squad_register` tool: tick (or clear) players on the open registration card, or ask
/// the assistant to pick the squad, then send the list.
pub fn squad_register(arguments: &Value) -> ToolResult {
    let names = names_arg(arguments, "players");
    let ask_assistant = arguments
        .get("ask_assistant")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if names.is_empty() && !ask_assistant {
        return Err(ToolError::invalid(
            "players must name at least one player unless ask_assistant is true",
            "Pass players as a list of player names, or pass ask_assistant true to let the assistant pick.",
        ));
    }
    let register = arguments
        .get("register")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let card = require_panel(REGISTRATION, "Inscrição do Plantel")?;
    let checkbox = wait_for(
        REGISTRATION,
        "the registration table binding its rows",
        || first_of_type("SICheckBox", &card.path),
    )?;
    let scroll = scroll_of(&checkbox)?
        .ok_or_else(|| not_confirmed(REGISTRATION, "the registration table has no scroll view"))?;
    let closed =
        !shown(json!({ "type": "SIText", "under": card.path, "text": REGISTRATION_CLOSED }))?
            .is_empty();

    let asked = if ask_assistant {
        Some(ask_assistant_registration(&card.path)?)
    } else {
        None
    };

    let mut players = Vec::new();
    for name in &names {
        players.push(register_one(&scroll, name, register)?);
    }
    let quotas = quotas(&card.path)?;
    let changed = asked.is_some()
        || players
            .iter()
            .any(|player| player["changed"] == json!(true));
    // Sent even when nothing changed: a new signing arrives ticked, and only sending the list
    // answers his message (live 2026-12-01, Lloris and Hoyos).
    let sent = if confirm {
        Some(send_list(&card.path, REGISTRATION)?)
    } else {
        None
    };
    Ok(json!({
        "asked_assistant": asked,
        "players": players,
        "quotas": quotas,
        "window_closed": closed,
        "sent": sent,
        "next_step": match (&sent, changed) {
            (Some(_), _) => "The list was sent: the team selection offers the registered players.",
            (None, true) => "Nothing was sent: call again with confirm true to send the list.",
            (None, false) => "Nothing changed and nothing was sent.",
        },
    }))
}

/// Press the screen's confirm button, answer its dialog, and wait for the screen to close.
fn send_list(screen: &str, panel: &str) -> Result<Value, ToolError> {
    let button = shown(json!({ "type": "SIText", "under": screen, "text": "Confirmar" }))?
        .into_iter()
        .find(|text| {
            let label = strip_markup(text.text.as_deref().unwrap_or_default()).to_lowercase();
            label.starts_with(CONFIRM_LABEL) && (panel != REGISTRATION || text.under(CAN_CONFIRM))
        })
        .ok_or_else(|| {
            not_confirmed(panel, format!("the {panel} screen shows no confirm button"))
        })?;
    let closes_on_confirm = !button.under("DontCloseOnConfirm");
    press(&button)?;
    let dialog = answer_dialog(true)?;
    if panel == REGISTRATION && closes_on_confirm {
        wait_for_panel_closed(panel, panel)?;
    }
    Ok(dialog)
}

/// The number an option or a row shows: "13" free, "13. Hugo Lloris" worn; none for "-".
pub(crate) fn shown_number(label: &str) -> Option<u32> {
    let label = strip_markup(label);
    let head = label
        .split_once(". ")
        .map_or(label.as_str(), |(head, _)| head);
    head.trim().parse().ok()
}

/// The numbers from 1 to 99 nobody wears.
pub(crate) fn free_numbers(worn: &[(String, Option<u32>)]) -> Vec<u32> {
    (1..=99)
        .filter(|number| !worn.iter().any(|(_, wears)| *wears == Some(*number)))
        .collect()
}

/// The player who wears `number`, other than `name`.
pub(crate) fn wearer<'a>(
    worn: &'a [(String, Option<u32>)],
    number: u32,
    name: &str,
) -> Option<&'a str> {
    worn.iter()
        .find(|(player, wears)| *wears == Some(number) && !same_player(player, name))
        .map(|(player, _)| player.as_str())
}

fn row_number(row: &str) -> Result<Option<String>, ToolError> {
    Ok(shown(json!({ "name": NUMBER_VALUE, "under": row }))?
        .into_iter()
        .find_map(|text| text.text.as_deref().map(strip_markup)))
}

/// Every player on the numbers table with the number he wears, the table read from the top.
fn worn_numbers(scroll: &str) -> Result<Vec<(String, Option<u32>)>, ToolError> {
    let max = bridge::ui_set_value(scroll, json!(0))?["max"]
        .as_f64()
        .unwrap_or(0.0);
    let mut worn: Vec<(String, Option<u32>)> = Vec::new();
    let mut offset = 0.0;
    for _ in 0..SCROLLS {
        pause();
        let values = shown(json!({ "name": NUMBER_VALUE, "under": scroll }))?;
        for (row, name) in named_rows(scroll)? {
            if worn.iter().any(|(seen, _)| *seen == name) {
                continue;
            }
            let number = values
                .iter()
                .find(|value| row_of(scroll, &value.path).as_deref() == Some(row.as_str()))
                .and_then(|value| value.text.as_deref())
                .and_then(shown_number);
            worn.push((name, number));
        }
        if offset >= max {
            break;
        }
        offset = (offset + SCROLL_STEP).min(max);
        bridge::ui_set_value(scroll, json!(offset))?;
    }
    Ok(worn)
}

/// In the open number list, press the enabled option `wanted` picks, scrolling the list (it is
/// virtualised: only about thirty of its hundred options are bound at once). False when no
/// option fits; the list is then still open.
fn pick_option(wanted: impl Fn(&str) -> bool) -> Result<bool, ToolError> {
    let first = wait_for(NUMBERS, "the number list opening", || {
        Ok(shown(json!({ "type": "DropdownRow" }))?.into_iter().next())
    })?;
    let Some(list) = scroll_of(&first)? else {
        return Ok(false);
    };
    let max = bridge::ui_set_value(&list, json!(0))?["max"]
        .as_f64()
        .unwrap_or(0.0);
    let mut offset = 0.0;
    for _ in 0..SCROLLS {
        pause();
        let options = shown(json!({ "type": "DropdownRow", "under": list }))?;
        let labels = labels(&options)?;
        if let Some(option) = options
            .iter()
            .zip(&labels)
            .find(|(option, label)| option.enabled && label.as_deref().is_some_and(&wanted))
            .map(|(option, _)| option)
        {
            press(option)?;
            return Ok(true);
        }
        if offset >= max {
            break;
        }
        offset = (offset + SCROLL_STEP).min(max);
        bridge::ui_set_value(&list, json!(offset))?;
    }
    Ok(false)
}

fn free_option(number: u32) -> impl Fn(&str) -> bool {
    move |label| strip_markup(label).trim() == number.to_string()
}

fn number_one(
    scroll: &str,
    name: &str,
    number: u32,
    worn: &[(String, Option<u32>)],
) -> Result<Value, ToolError> {
    if let Some(holder) = wearer(worn, number, name) {
        return Err(ToolError::invalid(
            format!("number {number} belongs to {holder}"),
            "Pick a free number, or free this one first by giving its holder another.",
        )
        .with_details(json!({ "holder": holder, "free": free_numbers(worn) })));
    }
    let (row, shown_name) = locate(scroll, name)?.ok_or_else(|| not_found(name, NUMBERS))?;
    let current = row_number(&row)?.unwrap_or_else(|| "-".into());
    if shown_number(&current) == Some(number) {
        return Ok(json!({ "name": shown_name, "number": number, "changed": false }));
    }
    let dropdown = first_of_type("SIDropdown", &row)?.ok_or_else(|| {
        not_confirmed(
            NUMBERS,
            format!("{shown_name}'s row has no number dropdown"),
        )
    })?;
    press(&dropdown)?;
    if !pick_option(free_option(number))? {
        // The list has no close of its own, and the row's own number is disabled while he wears
        // it: close it on the first free number, then give him his own back.
        if pick_option(|label| shown_number(label).is_some())? {
            pause();
            press(&dropdown)?;
            let back = shown_number(&current);
            pick_option(|label| match back {
                Some(back) => free_option(back)(label),
                None => strip_markup(label).trim() == "-",
            })?;
        }
        return Err(ToolError::invalid(
            format!("number {number} is not offered"),
            "Pick one of the free numbers.",
        )
        .with_details(json!({ "free": free_numbers(worn) })));
    }
    pause();
    let now_name = row_name(&row)?;
    let now = row_number(&row)?;
    if !now_name
        .as_deref()
        .is_some_and(|now| same_player(now, name))
        || now.as_deref().and_then(shown_number) != Some(number)
    {
        return Err(not_confirmed(
            NUMBERS,
            format!(
                "number {number} was picked for {shown_name} but the row reads {now_name:?} with {now:?}"
            ),
        ));
    }
    Ok(json!({ "name": shown_name, "number": number, "was": current, "changed": true }))
}

/// The `game_squad_numbers_set` tool: give players numbers on the open squad numbers screen, or
/// ask the assistant to auto-assign them, then send the list.
pub fn squad_numbers_set(arguments: &Value) -> ToolResult {
    let entries = arguments
        .get("numbers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let ask_assistant = arguments
        .get("ask_assistant")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut wanted: Vec<(String, u32)> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty());
        let number = entry
            .get("number")
            .and_then(Value::as_u64)
            .and_then(|number| u32::try_from(number).ok())
            .filter(|number| (1..=99).contains(number));
        let (Some(name), Some(number)) = (name, number) else {
            // Refuse the whole call: setting the others and leaving this one out would read as
            // done.
            return Err(ToolError::invalid(
                format!("numbers[{at}] needs a name and a number from 1 to 99: {entry}"),
                "Fix that entry and call again; nothing was changed.",
            ));
        };
        wanted.push((name.to_string(), number));
    }
    if wanted.is_empty() && !ask_assistant {
        return Err(ToolError::invalid(
            "numbers must hold at least one {name, number} unless ask_assistant is true",
            "Pass numbers as [{\"name\": \"Hugo Lloris\", \"number\": 13}], or pass ask_assistant true to let the assistant assign them.",
        ));
    }
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let screen = require_panel(NUMBERS, "Atribuir Numeração")?;
    // The table's dropdowns are the ones inside a scroll view; a filter above it is not.
    let scroll = wait_for(NUMBERS, "the numbers table binding its rows", || {
        for dropdown in shown(json!({ "type": "SIDropdown", "under": screen.path }))? {
            if let Some(scroll) = scroll_of(&dropdown)? {
                return Ok(Some(scroll));
            }
        }
        Ok(None)
    })?;

    let asked = if ask_assistant {
        Some(ask_assistant_numbers(&screen.path)?)
    } else {
        None
    };

    let mut players = Vec::new();
    for (name, number) in &wanted {
        // Read again for each player: the one before may have freed or taken a number.
        let worn = worn_numbers(&scroll)?;
        players.push(number_one(&scroll, name, *number, &worn)?);
    }
    let changed = asked.is_some()
        || players
            .iter()
            .any(|player| player["changed"] == json!(true));
    let sent = if confirm {
        Some(send_list(&screen.path, NUMBERS)?)
    } else {
        None
    };
    Ok(json!({
        "asked_assistant": asked,
        "players": players,
        "sent": sent,
        "next_step": match (&sent, changed) {
            (Some(_), _) => "The numbers were sent.",
            (None, true) => "Nothing was sent: call again with confirm true to send the numbers.",
            (None, false) => "Nothing changed and nothing was sent.",
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_belongs_to_the_row_below_the_scroll_content() {
        assert_eq!(
            row_of("0/6/1/2/0", "0/6/1/2/0/0/17/3/0/0/1").as_deref(),
            Some("0/6/1/2/0/0/17")
        );
        assert_eq!(row_of("0/6/1/2/0", "0/6/1/2/1/0/17"), None);
        assert_eq!(row_of("0/6/1/2/0", "0/6/1/2/0/0"), None);
    }

    #[test]
    fn a_number_reads_from_a_free_or_a_worn_option() {
        assert_eq!(shown_number("13"), Some(13));
        assert_eq!(shown_number("1. Jimmy Maurer"), Some(1));
        assert_eq!(shown_number("<b>7</b>"), Some(7));
        assert_eq!(shown_number("-"), None);
    }

    #[test]
    fn a_number_worn_by_another_player_names_him_and_the_free_ones_skip_it() {
        let worn = vec![
            ("Lyle Foster".to_string(), Some(9)),
            ("Michael Hoyos".to_string(), Some(7)),
            ("Sam Vines".to_string(), None),
        ];
        assert_eq!(wearer(&worn, 9, "M. Hoyos"), Some("Lyle Foster"));
        assert_eq!(wearer(&worn, 7, "M. Hoyos"), None);
        assert_eq!(wearer(&worn, 8, "M. Hoyos"), None);
        let free = free_numbers(&worn);
        assert_eq!(free.len(), 97);
        assert!(!free.contains(&9) && !free.contains(&7) && free.contains(&8));
    }

    #[test]
    fn a_bad_number_entry_refuses_the_whole_call_before_the_game() {
        let error = squad_numbers_set(&json!({"numbers": [
            {"name": "Hugo Lloris", "number": 13},
            {"name": "Sam Vines", "number": 0}
        ]}))
        .unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        assert!(error.message.contains("numbers[1]"), "{}", error.message);
    }

    #[test]
    fn empty_register_or_numbers_without_ask_assistant_is_refused() {
        let reg_err = squad_register(&json!({})).unwrap_err();
        assert_eq!(reg_err.code, Code::InvalidArgument);
        assert!(
            reg_err.message.contains("ask_assistant"),
            "{}",
            reg_err.message
        );

        let num_err = squad_numbers_set(&json!({})).unwrap_err();
        assert_eq!(num_err.code, Code::InvalidArgument);
        assert!(
            num_err.message.contains("ask_assistant"),
            "{}",
            num_err.message
        );
    }
}
