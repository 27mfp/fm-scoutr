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

use crate::game::career::answer_dialog;
use crate::game::labels::localized;
use crate::game::recruitment::same_player;
use crate::game::ui::{
    Element, LIST_STEP, LIST_VIEWS, READ_BACK_TRIES, find, labels, not_confirmed, panel_open,
    pause, press, read_until, scan_list, scroll_of, shown, strip_markup, wait_for,
    wait_for_panel_closed,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// The registration card a signing's "Inscrição do Plantel" opens.
const REGISTRATION: &str = "SquadRegistrationCard";
pub(super) const INTERNATIONAL: &str = "InternationalSquadRegistrationTool";
mod international;
/// The squad numbers screen a signing's "Atribuir Numeração" opens.
const NUMBERS: &str = "SquadNumbersTool";
/// A row's player name: the `primary-text` of the name button.
const PLAYER_NAME: &str = "primary-text";
const NAME_TEMPLATE: &str = "player-name-button-template";
/// The registration card's confirm button sits under this switch while it can be pressed.
const CAN_CONFIRM: &str = "CanConfirm";
/// The registration card's assistant-pick button sits under this switch while it can be pressed.
const CAN_ASK_ASSISTANT: &str = "CanAskAssistant";
/// Structural button names on `SquadRegistrationCard` and `SquadNumbersTool`:
/// - confirm: `button-primary-label` (registration, under `CanConfirm`) and
///   `button-primary-leading-icon-label` (numbers).
/// - ask assistant on `SquadNumbersTool`: third secondary button (`button-secondary-label` under
///   `button-secondary-label-2`), after Undo (`-0`) and Clear (`-1`), or `CanAskAssistant`.
const PRIMARY_LABEL_BUTTON: &str = "button-primary-label";
const PRIMARY_ICON_BUTTON: &str = "button-primary-leading-icon-label";
const SECONDARY_LABEL_BUTTON: &str = "button-secondary-label";
const NUMBERS_ASSISTANT_SLOT: &str = "button-secondary-label-2";
/// Mapped `label_ids.rs` fallbacks used only if a screen layout differs.
const CONFIRM_KEY: &str = "confirmar";
const ASK_ASSISTANT_KEY: &str = "ask assistant";
/// The number a squad numbers row shows: the dropdown's `SIText` named `value`.
const NUMBER_VALUE: &str = "value";
/// The quota lines of the registration card end with one of these ("26/30 Máx.").
const QUOTA_MARKS: [&str; 2] = ["Máx.", "Mín."];
/// The registration card's notice when the window is shut ("Inscrição fechada").
const REGISTRATION_CLOSED: &str = "Inscrição fechada";

const SQUAD_SCREEN: &str = "SquadScreen";

fn require_panel(panel: &str, action: &str) -> Result<Element, ToolError> {
    if !panel_open(panel)?
        && !crate::game::secondary_tabs::open_by_event(SQUAD_SCREEN, panel)?
        && !panel_open(panel)?
    {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the {panel} screen is not open"),
            format!(
                "Open it from SquadScreen or from the signing's message: game_inbox_open_action with action \"{action}\", then retry."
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
    scan_list(scroll, LIST_STEP, LIST_VIEWS, || {
        Ok(named_rows(scroll)?
            .into_iter()
            .find(|(_, name)| same_player(name, want)))
    })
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

/// Pick the squad numbers screen's ask-assistant button structurally: `CanAskAssistant` or
/// `button-secondary-label` under `button-secondary-label-2`.
fn pick_numbers_assistant_button(buttons: &[Element]) -> Option<&Element> {
    buttons.iter().find(|btn| {
        btn.under(CAN_ASK_ASSISTANT)
            || (btn.name.as_deref() == Some(SECONDARY_LABEL_BUTTON)
                && btn.under(NUMBERS_ASSISTANT_SLOT))
    })
}

/// Press the squad numbers screen's assistant auto-assign button structurally (falling back to
/// mapped `label_ids.rs` key `"ask assistant"` if a variant lacks the expected button slot).
fn ask_assistant_numbers(screen: &str) -> Result<String, ToolError> {
    let buttons = shown(json!({ "type": "SIButton", "under": screen, "limit": 200 }))?;
    let button = if let Some(btn) = pick_numbers_assistant_button(&buttons) {
        btn.clone()
    } else {
        shown(json!({ "type": "SIText", "under": screen }))?
            .into_iter()
            .find(|text| {
                let label = strip_markup(text.text.as_deref().unwrap_or_default()).to_lowercase();
                text.under(CAN_ASK_ASSISTANT)
                    || localized(&[ASK_ASSISTANT_KEY])
                        .iter()
                        .any(|prefix| label.starts_with(prefix.as_str()))
            })
            .ok_or_else(|| {
                not_confirmed(
                    NUMBERS,
                    "the squad numbers screen shows no assistant auto-assign button",
                )
            })?
    };
    let label = shown(json!({ "type": "SIText", "under": button.path, "limit": 5 }))?
        .into_iter()
        .find_map(|el| el.text.map(|t| strip_markup(&t)))
        .or_else(|| button.text.as_deref().map(strip_markup))
        .unwrap_or_default();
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
    for mark in localized(&QUOTA_MARKS) {
        for text in shown(json!({ "type": "SIText", "under": card, "text": mark }))? {
            let line = strip_markup(text.text.as_deref().unwrap_or_default());
            if !lines.contains(&line) {
                lines.push(line);
            }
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
    let want = if register { "true" } else { "false" };
    let (_, (now_name, now)) = read_until(
        READ_BACK_TRIES,
        || {
            Ok((
                row_name(&row)?,
                first_of_type("SICheckBox", &row)?.and_then(|checkbox| checkbox.value),
            ))
        },
        |(_, now): &(Option<String>, Option<String>)| now.as_deref() == Some(want),
    )?;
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

/// Preview one registration change without pressing its checkbox.
fn plan_register_one(scroll: &str, name: &str, register: bool) -> Result<(Value, bool), ToolError> {
    let (row, shown_name) = locate(scroll, name)?.ok_or_else(|| not_found(name, REGISTRATION))?;
    let checkbox = first_of_type("SICheckBox", &row)?.ok_or_else(|| {
        not_confirmed(REGISTRATION, format!("{shown_name}'s row has no checkbox"))
    })?;
    let before = checkbox.value.as_deref() == Some("true");
    let will_change = before != register;
    if will_change && !checkbox.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{shown_name}'s registration is locked: the card does not let it change"),
            "Leave this player out; a loan or a closed window locks the row.",
        )
        .with_details(json!({ "name": shown_name, "registered": before })));
    }
    Ok((
        json!({
            "name": shown_name,
            "current_registered": before,
            "target_registered": register,
            "will_change": will_change,
        }),
        will_change,
    ))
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
    let apply = arguments
        .get("confirm")
        .or_else(|| arguments.get("apply"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if panel_open(INTERNATIONAL)? {
        return international::run(arguments, &names, ask_assistant, register, apply);
    }
    let card = require_panel(REGISTRATION, "Inscrição do Plantel")?;
    let checkbox = wait_for(
        REGISTRATION,
        "the registration table binding its rows",
        || first_of_type("SICheckBox", &card.path),
    )?;
    let scroll = scroll_of(&checkbox)?
        .ok_or_else(|| not_confirmed(REGISTRATION, "the registration table has no scroll view"))?;
    let mut closed = false;
    for notice in localized(&[REGISTRATION_CLOSED]) {
        if !shown(json!({ "type": "SIText", "under": card.path, "text": notice }))?.is_empty() {
            closed = true;
            break;
        }
    }

    let mut preview = Vec::new();
    let mut planned_changes = 0usize;
    for name in &names {
        let (entry, will_change) = plan_register_one(&scroll, name, register)?;
        if will_change {
            planned_changes += 1;
        }
        preview.push(entry);
    }
    let planned_count = planned_changes + usize::from(ask_assistant);
    if !apply {
        let quotas = quotas(&card.path)?;
        return Ok(json!({
            "applied": false,
            "dry_run": true,
            "planned_count": planned_count,
            "asked_assistant": if ask_assistant { Some("planned") } else { None },
            "players": preview,
            "quotas": quotas,
            "window_closed": closed,
            "sent": null,
            "next_step": format!(
                "Dry run: nothing was changed or sent. Call game_squad_register with apply: true and expect: {planned_count} to apply and send the list."
            ),
        }));
    }

    crate::write_guard::check_expect(arguments, planned_count, "registration changes")?;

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
    // Sent even when nothing changed: a new signing arrives ticked, and only sending the list
    // answers his message (live 2026-12-01, Lloris and Hoyos).
    let sent = send_list(&card.path, REGISTRATION)?;
    let confirmed = sent
        .get("confirmed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let next_step = if confirmed {
        "The list was sent: the team selection offers the registered players."
    } else {
        "The confirm button is disabled: check quotas for an unmet rule (e.g. U-23 maximum) or no unsent changes."
    };
    Ok(json!({
        "applied": true,
        "planned_count": planned_count,
        "asked_assistant": asked,
        "players": players,
        "quotas": quotas,
        "window_closed": closed,
        "sent": Some(sent),
        "next_step": next_step,
    }))
}

/// Pick the confirm `SIButton` on `SquadRegistrationCard` (`button-primary-label` under
/// `CanConfirm`) or `SquadNumbersTool` (`button-primary-leading-icon-label` / `button-primary-label`).
fn pick_confirm_button<'a>(buttons: &'a [Element], panel: &str) -> Option<&'a Element> {
    buttons.iter().find(|btn| {
        let is_primary = matches!(
            btn.name.as_deref(),
            Some(PRIMARY_LABEL_BUTTON | PRIMARY_ICON_BUTTON)
        );
        is_primary && (panel != REGISTRATION || btn.under(CAN_CONFIRM))
    })
}

/// Press the screen's confirm button, answer its dialog, and wait for the screen to close.
fn send_list(screen: &str, panel: &str) -> Result<Value, ToolError> {
    let buttons = shown(json!({ "type": "SIButton", "under": screen, "limit": 200 }))?;
    let button = if let Some(btn) = pick_confirm_button(&buttons, panel) {
        btn.clone()
    } else {
        let confirm_labels = localized(&[CONFIRM_KEY]);
        let mut candidates = Vec::new();
        for label in &confirm_labels {
            candidates.extend(shown(
                json!({ "type": "SIText", "under": screen, "text": label }),
            )?);
        }
        candidates
            .into_iter()
            .find(|text| {
                let label = strip_markup(text.text.as_deref().unwrap_or_default()).to_lowercase();
                confirm_labels
                    .iter()
                    .any(|want| label.starts_with(want.as_str()))
                    && (panel != REGISTRATION || text.under(CAN_CONFIRM))
            })
            .ok_or_else(|| {
                not_confirmed(panel, format!("the {panel} screen shows no confirm button"))
            })?
    };
    if !button.enabled {
        return Ok(json!({
            "confirmed": false,
            "unchanged": true,
            "note": "confirm button is disabled (unchanged list or unmet registration quota)",
        }));
    }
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
    let mut worn: Vec<(String, Option<u32>)> = Vec::new();
    scan_list(scroll, LIST_STEP, LIST_VIEWS, || {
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
        Ok(None::<()>)
    })?;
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
    let option = scan_list(&list, LIST_STEP, LIST_VIEWS, || {
        let options = shown(json!({ "type": "DropdownRow", "under": list }))?;
        let labels = labels(&options)?;
        Ok(options
            .into_iter()
            .zip(labels)
            .find(|(option, label)| option.enabled && label.as_deref().is_some_and(&wanted))
            .map(|(option, _)| option))
    })?;
    match option {
        Some(option) => {
            press(&option)?;
            Ok(true)
        }
        None => Ok(false),
    }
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
    let apply = arguments
        .get("confirm")
        .or_else(|| arguments.get("apply"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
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

    // Plan all requested changes against the current worn table without mutating any control.
    let mut simulated = worn_numbers(&scroll)?;
    let mut preview = Vec::new();
    let mut planned_changes = 0usize;
    for (name, number) in &wanted {
        if let Some(holder) = wearer(&simulated, *number, name) {
            return Err(ToolError::invalid(
                format!("number {number} belongs to {holder}"),
                "Pick a free number, or free this one first by giving its holder another.",
            )
            .with_details(json!({ "holder": holder, "free": free_numbers(&simulated) })));
        }
        let Some((shown_name, current)) = simulated
            .iter()
            .find(|(player, _)| same_player(player, name))
            .cloned()
        else {
            return Err(not_found(name, NUMBERS));
        };
        let will_change = current != Some(*number);
        if will_change {
            planned_changes += 1;
            if let Some(entry) = simulated
                .iter_mut()
                .find(|(player, _)| same_player(player, name))
            {
                entry.1 = Some(*number);
            }
        }
        preview.push(json!({
            "name": shown_name,
            "current_number": current,
            "target_number": number,
            "will_change": will_change,
        }));
    }
    let planned_count = planned_changes + usize::from(ask_assistant);

    if !apply {
        return Ok(json!({
            "applied": false,
            "dry_run": true,
            "planned_count": planned_count,
            "asked_assistant": if ask_assistant { Some("planned") } else { None },
            "players": preview,
            "sent": null,
            "next_step": format!(
                "Dry run: nothing was changed or sent. Call game_squad_numbers_set with apply: true and expect: {planned_count} to apply and send the numbers."
            ),
        }));
    }

    crate::write_guard::check_expect(arguments, planned_count, "squad number changes")?;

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
    let sent = send_list(&screen.path, NUMBERS)?;
    let confirmed = sent
        .get("confirmed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let next_step = if confirmed {
        "The numbers were sent."
    } else {
        "The confirm button is disabled: no unsent squad-number changes."
    };
    Ok(json!({
        "applied": true,
        "planned_count": planned_count,
        "asked_assistant": asked,
        "players": players,
        "sent": Some(sent),
        "next_step": next_step,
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

    #[test]
    fn registration_and_numbers_buttons_are_picked_structurally() {
        let mk = |path: &str, name: &str, anc: &[&str]| {
            Element::parse(&json!({
                "type": "SIButton",
                "path": path,
                "name": name,
                "shown": true,
                "ancestors": anc,
            }))
        };
        let reg_buttons = vec![
            mk("0/r/0", SECONDARY_LABEL_BUTTON, &["Clear", "CanClear"]),
            mk(
                "0/r/1",
                PRIMARY_LABEL_BUTTON,
                &["DontCloseOnConfirm", CAN_CONFIRM],
            ),
        ];
        assert_eq!(
            pick_confirm_button(&reg_buttons, REGISTRATION)
                .unwrap()
                .path,
            "0/r/1"
        );

        let num_buttons = vec![
            mk(
                "0/n/0",
                SECONDARY_LABEL_BUTTON,
                &["button-secondary-label-0", "TableView"],
            ),
            mk(
                "0/n/1",
                SECONDARY_LABEL_BUTTON,
                &["button-secondary-label-1", "TableView"],
            ),
            mk(
                "0/n/2",
                SECONDARY_LABEL_BUTTON,
                &[NUMBERS_ASSISTANT_SLOT, "TableView"],
            ),
            mk(
                "0/n/3",
                PRIMARY_ICON_BUTTON,
                &["button-primary-leading-icon-label-0", "TableView"],
            ),
        ];
        assert_eq!(
            pick_numbers_assistant_button(&num_buttons).unwrap().path,
            "0/n/2"
        );
        assert_eq!(
            pick_confirm_button(&num_buttons, NUMBERS).unwrap().path,
            "0/n/3"
        );
    }

    #[test]
    fn send_list_returns_unchanged_when_confirm_button_is_disabled() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        let server = ScriptedServer::start(|line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let result = match req["op"].as_str().unwrap() {
                "ui_find" => json!({"matches": [{
                    "path": "0/reg/confirm",
                    "name": PRIMARY_LABEL_BUTTON,
                    "type": "SIButton",
                    "text": "Confirmar",
                    "shown": true,
                    "enabled": false,
                    "ancestors": [CAN_CONFIRM, "DontCloseOnConfirm"]
                }]}),
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let out = send_list("0/reg", REGISTRATION).unwrap();
        assert_eq!(out["confirmed"], json!(false));
        assert_eq!(out["unchanged"], json!(true));
    }
}
