//! Which of the club's tactics is the active one (ADR 0011: composed in Rust on `ui_find` and
//! `ui_press`).
//!
//! The tactics screen (`TacticalPlannerTool`) heads its pitch with a `tactics-picker`: the active
//! slot under `active`, its number under `number` and its label as the SIText `text` under
//! `text-icon` ("4-3-3 MD Com Extremos Positivo - Controlo da Posse de Bola"), and one button per
//! other slot, an SIText holding only the slot's number. Pressing a number makes that tactic the
//! active one: the one the team selection fields and the match is played with. Live (2026-12-01,
//! Houston career): slot 3 held "5-2-3 MD Com Extremos Cauteloso - Contra-Ataque Directo" while
//! the training was built on slot 1's 4-3-3; pressing "1" moved the header and the starting XI
//! to the 4-3-3. The team selection screen shows the same picker (live, 2026-12-02), so there the
//! tool presses it in place and leaves that screen open.

use serde_json::{Value, json};

use crate::game::ui::*;
use crate::reply::{Backend, Code, ToolError, ToolResult};

const TACTIC_TOOL: &str = "TacticalPlannerTool";
const MENU_BAR: &str = "MenuBar";
const TACTICS_BUTTON: &str = "ClubTacticsButton";
const PICKER: &str = "tactics-picker";
const ACTIVE: &str = "active";
const ACTIVE_NUMBER: &str = "number";
const ACTIVE_LABEL: &str = "text";
const ACTIVE_LABEL_FRAME: &str = "text-icon";
/// Polls for the picker's header to follow a press.
const SWITCH_TRIES: u32 = 20;

/// What the picker shows: the active slot with its label, and the other slots' number texts.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Picker {
    pub(crate) active: Option<(u8, String)>,
    pub(crate) others: Vec<(u8, Element)>,
}

fn slot_number(element: &Element) -> Option<u8> {
    element
        .text
        .as_deref()
        .map(strip_markup)
        .and_then(|text| text.trim().parse().ok())
        .filter(|slot| (1..=3).contains(slot))
}

/// Read the picker from the texts under it.
pub(crate) fn parse_picker(texts: &[Element]) -> Picker {
    let mut picker = Picker::default();
    let mut active_slot = None;
    let mut active_label = None;
    for text in texts.iter().filter(|text| text.shown && text.under(PICKER)) {
        if text.under(ACTIVE) {
            if text.under(ACTIVE_NUMBER) {
                active_slot = active_slot.or(slot_number(text));
            } else if text.name.as_deref() == Some(ACTIVE_LABEL) && text.under(ACTIVE_LABEL_FRAME) {
                active_label = text.text.as_deref().map(strip_markup);
            }
        } else if let Some(slot) = slot_number(text) {
            picker.others.push((slot, text.clone()));
        }
    }
    picker.active = active_slot.map(|slot| (slot, active_label.unwrap_or_default()));
    picker
}

fn read_picker() -> Result<Picker, ToolError> {
    Ok(parse_picker(&shown(json!({ "type": "SIText" }))?))
}

/// Open the tactics screen with the menu bar's tactics button, unless a picker is already on
/// screen. The team selection screen (`FullScreenTeamSelection`) heads its pitch with the same
/// picker, so a lineup edit switches tactic without leaving it; the tactics screen is opened only
/// from screens that show no picker, and stays open.
fn open_tactics() -> Result<(), ToolError> {
    if read_picker()?.active.is_some() {
        return Ok(());
    }
    if open_panels()?.iter().any(|panel| panel == TACTIC_TOOL) {
        return Ok(());
    }
    let button = shown_under(TACTICS_BUTTON, "SIText")?
        .into_iter()
        .find(|element| element.under(MENU_BAR))
        .ok_or_else(|| {
            ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "the tactics screen is closed and the menu bar shows no tactics button",
                "Close the screen in front (a match, a dialog) and retry.",
            )
        })?;
    press(&button)?;
    wait_for_panel("tactics", TACTIC_TOOL)
}

/// Make `slot` the active tactic and return its label.
fn switch_to(slot: u8) -> Result<String, ToolError> {
    let picker = read_picker()?;
    if let Some((_, label)) = picker.active.as_ref().filter(|(active, _)| *active == slot) {
        return Ok(label.clone());
    }
    let (_, button) = picker
        .others
        .iter()
        .find(|(other, _)| *other == slot)
        .ok_or_else(|| {
            ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!("the tactic picker has no slot {slot}"),
                "Call game_tactic_choose without arguments to see the slots the club has.",
            )
        })?;
    press(button)?;
    wait_tries(
        "tactics",
        &format!("tactic slot {slot} becoming the active one"),
        SWITCH_TRIES,
        || {
            Ok(read_picker()?
                .active
                .filter(|(active, label)| *active == slot && !label.is_empty())
                .map(|(_, label)| label))
        },
    )
}

/// The `game_tactic_choose` tool: make one of the club's tactics the active one, by slot or by
/// text its label contains; with neither, report the active one and the other slots.
pub fn tactic_choose(arguments: &Value) -> ToolResult {
    let want_slot = match arguments.get("slot").and_then(Value::as_u64) {
        Some(slot @ 1..=3) => Some(slot as u8),
        Some(slot) => {
            return Err(ToolError::new(
                Code::InvalidArgument,
                Backend::GameBridge,
                format!("slot {slot} is out of range"),
                "Pass a slot from 1 to 3.",
            ));
        }
        None => None,
    };
    let want_name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(|name| name.trim().to_lowercase())
        .filter(|name| !name.is_empty());

    open_tactics()?;
    let before = wait_for("tactics", "the tactic picker showing", || {
        let picker = read_picker()?;
        Ok(picker.active.is_some().then_some(picker))
    })?;
    let (from_slot, from_label) = before.active.clone().unwrap_or_default();
    let slots = |picker: &Picker| -> Vec<u8> {
        let mut slots: Vec<u8> = picker.others.iter().map(|(slot, _)| *slot).collect();
        slots.extend(picker.active.as_ref().map(|(slot, _)| *slot));
        slots.sort_unstable();
        slots
    };

    let mut seen = vec![json!({ "slot": from_slot, "tactic": from_label })];
    let (slot, label) = match (want_slot, &want_name) {
        (Some(slot), _) => (slot, switch_to(slot)?),
        (None, Some(name)) => {
            let matches = |label: &str| label.to_lowercase().contains(name.as_str());
            if matches(&from_label) {
                (from_slot, from_label.clone())
            } else {
                let mut found = None;
                for slot in slots(&before).into_iter().filter(|slot| *slot != from_slot) {
                    let label = switch_to(slot)?;
                    seen.push(json!({ "slot": slot, "tactic": label }));
                    if matches(&label) {
                        found = Some((slot, label));
                        break;
                    }
                }
                match found {
                    Some(found) => found,
                    None => {
                        switch_to(from_slot)?;
                        return Err(ToolError::new(
                            Code::NotFound,
                            Backend::GameBridge,
                            format!("no tactic's label contains {name:?}; slot {from_slot} is active again"),
                            "Pass text from one of the tactics listed, or a slot number.",
                        )
                        .with_details(json!({ "tactics": seen })));
                    }
                }
            }
        }
        (None, None) => {
            return Ok(json!({
                "slot": from_slot,
                "tactic": from_label,
                "changed": false,
                "slots": slots(&before),
                "next_step": "Pass slot or name to make another tactic the active one.",
            }));
        }
    };
    Ok(json!({
        "slot": slot,
        "tactic": label,
        "changed": slot != from_slot,
        "previous": { "slot": from_slot, "tactic": from_label },
        "slots": slots(&read_picker()?),
        "next_step": "The team selection now fields this tactic: call game_quick_pick if the eleven no longer fits it, then game_match_play.",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    fn text(name: Option<&str>, content: &str, ancestors: &[&str]) -> Element {
        Element::parse(&json!({
            "path": format!("0/{content}"), "name": name, "text": content, "shown": true,
            "ancestors": ancestors,
        }))
    }

    #[test]
    fn the_picker_reads_the_active_tactic_and_the_other_slots() {
        let texts = vec![
            text(None, "1", &["LHS", PICKER, "Header"]),
            text(
                None,
                "",
                &[
                    ACTIVE_NUMBER,
                    "buttons-hero-toggle-buttons-active",
                    ACTIVE,
                    PICKER,
                ],
            ),
            text(
                None,
                "3",
                &[
                    ACTIVE_NUMBER,
                    "buttons-hero-toggle-buttons-active",
                    ACTIVE,
                    PICKER,
                ],
            ),
            text(
                Some(ACTIVE_LABEL),
                "5-2-3 MD Com Extremos Cauteloso - Contra-Ataque Directo",
                &[
                    ACTIVE_LABEL_FRAME,
                    "buttons-hero-toggle-buttons-active",
                    ACTIVE,
                    PICKER,
                ],
            ),
            text(None, "2", &[PICKER, "Header"]),
            text(None, "Minnesota", &["ClubLink", "Header"]),
        ];
        let picker = parse_picker(&texts);
        assert_eq!(
            picker.active,
            Some((
                3,
                "5-2-3 MD Com Extremos Cauteloso - Contra-Ataque Directo".to_string()
            ))
        );
        let others: Vec<u8> = picker.others.iter().map(|(slot, _)| *slot).collect();
        assert_eq!(others, vec![1, 2]);
    }

    /// A game whose picker holds an active slot; pressing another slot's text makes it active.
    /// `with_picker` is false for a screen with no picker (the Portal).
    fn game(with_picker: bool, panels: &'static [&'static str]) -> ScriptedServer {
        let mut active = 1u8;
        let labels = ["", "4-3-3", "4-4-2", "5-2-3"];
        let element = |slot: u8, name: Option<&str>, text: &str, ancestors: Value| {
            json!({"path": format!("p/{slot}/{text}"), "name": name, "text": text, "shown": true,
                   "ancestors": ancestors})
        };
        ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => json!({"open_panels": panels}),
                "ui_find" if with_picker => {
                    let mut matches = vec![
                        element(
                            active,
                            None,
                            &active.to_string(),
                            json!(["number", "active", PICKER]),
                        ),
                        element(
                            active,
                            Some(ACTIVE_LABEL),
                            labels[active as usize],
                            json!([ACTIVE_LABEL_FRAME, "active", PICKER]),
                        ),
                    ];
                    for slot in (1..=3).filter(|slot| *slot != active) {
                        matches.push(element(
                            slot,
                            None,
                            &slot.to_string(),
                            json!([PICKER, "Header"]),
                        ));
                    }
                    json!({"matches": matches})
                }
                "ui_find" => json!({"matches": []}),
                "ui_press" => {
                    let path = request["path"].as_str().unwrap();
                    active = path.split('/').nth(1).unwrap().parse().unwrap();
                    json!({"dispatched": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        })
    }

    #[test]
    fn a_tactic_is_chosen_in_place_from_the_team_selection_screen() {
        let server = game(true, &["FullScreenTeamSelection"]);
        let _env = BridgeEnv::set(server.addr());
        let reply = tactic_choose(&json!({"slot": 2})).unwrap();
        assert_eq!(reply["slot"], json!(2));
        assert_eq!(reply["tactic"], json!("4-4-2"));
        assert_eq!(reply["changed"], json!(true));
        assert_eq!(reply["previous"]["slot"], json!(1));
        let presses: Vec<_> = server
            .requests()
            .into_iter()
            .filter(|request| request["op"] == json!("ui_press"))
            .collect();
        assert_eq!(presses.len(), 1, "only the picker's slot is pressed");
        assert_eq!(presses[0]["path"], json!("p/2/2"));
    }

    #[test]
    fn a_screen_with_no_picker_and_no_tactics_button_is_refused() {
        let server = game(false, &["PortalScreen"]);
        let _env = BridgeEnv::set(server.addr());
        let error = tactic_choose(&json!({"slot": 2})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
        assert!(
            error.message.contains("no tactics button"),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_slot_out_of_range_is_refused_before_the_game_is_touched() {
        let error = tactic_choose(&json!({"slot": 4})).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
    }
}
