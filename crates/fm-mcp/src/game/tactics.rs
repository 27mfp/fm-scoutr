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

use crate::game::labels;
use crate::game::recruitment::same_player;
use crate::game::ui::*;
use crate::reply::{Backend, Code, ToolError, ToolResult};

const TACTIC_TOOL: &str = "TacticalPlannerTool";
const TEAM_SELECTION: &str = "FullScreenTeamSelection";
const TEAM_INSTRUCTIONS_BLOCK: &str = "TeamInstructionsBlock";
const TEAM_INSTRUCTIONS_PITCH: &str = "TeamInstructionsPitch";
const OPPOSITION_TOOL: &str = "OnThePitchOppositionInstructionsTool";
const SHAPE_AND_INSTRUCTIONS: &str = "FMShapeAndInstructionsButtons";
const TEAM_SHAPE_BUTTON: &str = "team-shape";
const TEAM_INSTRUCTIONS_BUTTON: &str = "team-instructions";
const SECONDARY_TABS_LIST: &str = "SecondaryTabsList";
const SECONDARY_DROPDOWN: &str = "SecondaryTabDropdownButton";
/// `SecondaryTabsList` on `FullScreenTeamSelection` appears in two layouts:
/// - 4-tab bar (4 `SIButton`s, no dropdown): Overview (0), Set Pieces (1), Penalties (2),
///   Opposition Instructions (3).
/// - 6-tab bar (5 `SIButton`s + 1 `SecondaryTabDropdownButton` for Opposition): Overview (0),
///   Set Pieces (1), Penalties (2), Tactical Feedback (3), Data Hub (4); Opposition Instructions
///   is `NavEntry[0]` inside the unique `SecondaryTabDropdownButton`.
const TEAM_SELECTION_SHORT_TAB_COUNT: usize = 4;
const TEAM_SELECTION_FULL_BUTTON_COUNT: usize = 5;
const SET_PIECES_TAB_INDEX: usize = 1;
const PENALTIES_TAB_INDEX: usize = 2;
const OPPOSITION_TAB_INDEX: usize = 3;
/// Mapped `label_ids.rs` keys used only if `SecondaryTabsList` shows a different tab count.
const SET_PIECES_KEY: [&str; 1] = ["bolas paradas"];
const PENALTIES_KEY: [&str; 1] = ["penáltis"];
const OPPOSITION_KEY: [&str; 1] = ["instruções sobre oponentes"];
const OPPOSITION_MENU_ENTRY_COUNT: usize = 3;
const OPPOSITION_INSTRUCTIONS_MENU_INDEX: usize = 0;
const OPPOSITION_DROPDOWN_ENTRY_KEY: [&str; 1] = ["adversário"];
const MAX_STEP_CLICKS: usize = 8;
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
pub(crate) fn open_tactics() -> Result<(), ToolError> {
    if read_picker()?.active.is_some() {
        return Ok(());
    }
    if open_panels()?.iter().any(|panel| panel == TACTIC_TOOL) {
        return Ok(());
    }
    let navigation = shown(json!({"type":"SIText"}))?;
    let club = navigation
        .iter()
        .find(|e| e.enabled && e.under(TACTICS_BUTTON) && e.under(MENU_BAR));
    let nation = navigation
        .iter()
        .find(|e| e.enabled && e.under("NationTacticsButton") && e.under("ManagingNationButtons"));
    let button = match (club, nation) {
        (Some(button), None) | (None, Some(button)) => button,
        (Some(_), Some(_)) => {
            return Err(not_confirmed(
                "tactics",
                "both national and club tactics buttons are active; nothing was pressed",
            ));
        }
        (None, None) => {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "the tactics screen is closed and the menu bar shows no tactics button",
                "Close the screen in front (a match, a dialog) and retry.",
            ));
        }
    };
    press(button)?;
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

/// Pick a direct `SIButton` subtab from `FullScreenTeamSelection`'s `SecondaryTabsList`:
/// structurally by slot index for the known 4-button (Overview/Set Pieces/Penalties/Opposition)
/// and 5-button (Overview/Set Pieces/Penalties/Feedback/Data Hub) bars, falling back to a mapped
/// `label_ids.rs` key otherwise.
fn pick_team_selection_tab<'a>(
    buttons: &'a [Element],
    texts: &'a [Element],
    slot_index: usize,
    fallback_key: &[&str],
) -> Option<&'a Element> {
    let known_direct = buttons.len() == TEAM_SELECTION_SHORT_TAB_COUNT
        || (buttons.len() == TEAM_SELECTION_FULL_BUTTON_COUNT && slot_index < OPPOSITION_TAB_INDEX);
    if known_direct {
        return buttons.get(slot_index);
    }
    texts
        .iter()
        .find(|el| plain(el).is_some_and(|s| labels::is_label(&s, fallback_key)))
}

/// Pick the Opposition Instructions `NavEntry` from the Opposition dropdown menu on the 6-tab
/// `SecondaryTabsList` bar: structurally slot 0 of the 3-entry menu, with mapped `label_ids.rs`
/// fallback otherwise.
fn pick_opposition_instructions_entry(entries: &[Element]) -> Option<&Element> {
    if entries.len() == OPPOSITION_MENU_ENTRY_COUNT {
        return entries.get(OPPOSITION_INSTRUCTIONS_MENU_INDEX);
    }
    entries
        .iter()
        .find(|el| plain(el).is_some_and(|s| labels::is_label(&s, &OPPOSITION_DROPDOWN_ENTRY_KEY)))
}

/// Open a direct subtab panel (`OnThePitchSetPiecesTool`, `OnThePitchPenaltiesTool`) on
/// `FullScreenTeamSelection` via `SecondaryTabsList`.
fn open_team_selection_subtab(
    step: &str,
    panel: &str,
    slot_index: usize,
    fallback_key: &[&str],
) -> Result<(), ToolError> {
    if open_panels()?.iter().any(|p| p == panel) {
        return Ok(());
    }
    if !open_panels()?.iter().any(|p| p == TEAM_SELECTION) {
        crate::game::bridge::open_tab(Some(TEAM_SELECTION))?;
        wait_for_panel(step, TEAM_SELECTION)?;
        pause();
    }
    let tab = wait_for(
        step,
        &format!("{panel} tab in {SECONDARY_TABS_LIST}"),
        || {
            let Some(bar) = shown(json!({ "name": SECONDARY_TABS_LIST, "limit": 5 }))?
                .into_iter()
                .next()
            else {
                return Ok(None);
            };
            let buttons = shown(json!({ "type": "SIButton", "under": bar.path, "limit": 20 }))?;
            if let Some(hit) = pick_team_selection_tab(&buttons, &[], slot_index, fallback_key) {
                return Ok(Some(hit.clone()));
            }
            let texts = shown(json!({ "type": "SIText", "under": bar.path, "limit": 20 }))?;
            Ok(pick_team_selection_tab(&buttons, &texts, slot_index, fallback_key).cloned())
        },
    )?;
    press(&tab)?;
    wait_for_panel(step, panel)?;
    pause();
    Ok(())
}

/// Open `OnThePitchOppositionInstructionsTool` from `FullScreenTeamSelection`'s
/// `SecondaryTabsList`: either directly via button slot 3 (4-tab bar) or via the unique
/// `SecondaryTabDropdownButton` -> `NavEntry[0]` (6-tab bar).
fn open_opposition_subtab(step: &str) -> Result<(), ToolError> {
    if open_panels()?.iter().any(|p| p == OPPOSITION_TOOL) {
        return Ok(());
    }
    if !open_panels()?.iter().any(|p| p == TEAM_SELECTION) {
        crate::game::bridge::open_tab(Some(TEAM_SELECTION))?;
        wait_for_panel(step, TEAM_SELECTION)?;
        pause();
    }
    enum Target {
        Direct(Element),
        Dropdown(Element),
    }
    let target = wait_for(
        step,
        "the opposition instructions tab in SecondaryTabsList",
        || {
            let Some(bar) = shown(json!({ "name": SECONDARY_TABS_LIST, "limit": 5 }))?
                .into_iter()
                .next()
            else {
                return Ok(None);
            };
            let dropdowns =
                shown(json!({ "name": SECONDARY_DROPDOWN, "under": bar.path, "limit": 10 }))?;
            if dropdowns.len() == 1 {
                return Ok(Some(Target::Dropdown(
                    dropdowns.into_iter().next().unwrap(),
                )));
            }
            let buttons = shown(json!({ "type": "SIButton", "under": bar.path, "limit": 20 }))?;
            if let Some(hit) =
                pick_team_selection_tab(&buttons, &[], OPPOSITION_TAB_INDEX, &OPPOSITION_KEY)
            {
                return Ok(Some(Target::Direct(hit.clone())));
            }
            let texts = shown(json!({ "type": "SIText", "under": bar.path, "limit": 20 }))?;
            Ok(
                pick_team_selection_tab(&buttons, &texts, OPPOSITION_TAB_INDEX, &OPPOSITION_KEY)
                    .cloned()
                    .map(Target::Direct),
            )
        },
    )?;
    match target {
        Target::Direct(tab) => {
            press(&tab)?;
        }
        Target::Dropdown(dropdown) => {
            press(&dropdown)?;
            let entry = poll_for(MENU_TRIES, || {
                let Some(menu) = find(json!({ "name": "FloatingElement", "limit": 5 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0)
                else {
                    return Ok(None);
                };
                let level = format!("{}/{}", menu.path, menu.children.saturating_sub(1));
                let entries = shown(json!({ "name": "NavEntry", "under": level, "limit": 15 }))?;
                if let Some(hit) = pick_opposition_instructions_entry(&entries) {
                    return Ok(Some(hit.clone()));
                }
                let texts = shown(json!({ "type": "SIText", "under": level, "limit": 20 }))?;
                Ok(pick_opposition_instructions_entry(&texts).cloned())
            })?
            .ok_or_else(|| {
                not_confirmed(step, "the opposition dropdown shows no instructions entry")
            })?;
            press(&entry)?;
        }
    }
    wait_for_panel(step, OPPOSITION_TOOL)?;
    pause();
    Ok(())
}

/// Put the team selection back on its formation tab (`team-shape` under
/// `FMShapeAndInstructionsButtons`). With the team instructions tab left open the game binds no
/// pitch slot, and `game_roles_read`, `game_player_instructions_*` and `game_lineup_read` all
/// find an empty pitch (live 2026-12-02). Best effort: a missing button leaves the screen as it
/// is.
fn leave_team_instructions() {
    let Ok(buttons) = shown(json!({
        "name": TEAM_SHAPE_BUTTON,
        "type": "SIButton",
        "limit": 5
    })) else {
        return;
    };
    if let Some(tab) = buttons
        .into_iter()
        .find(|el| el.under(SHAPE_AND_INSTRUCTIONS))
    {
        let _ = press(&tab);
        pause();
    }
}

fn ensure_team_instructions_open() -> Result<(String, String), ToolError> {
    let step = "open team instructions";
    if !open_panels()?.iter().any(|p| p == TEAM_SELECTION) {
        crate::game::bridge::open_tab(Some(TEAM_SELECTION))?;
        wait_for_panel(step, TEAM_SELECTION)?;
        pause();
    }
    // `shown`, not `find`: the block stays in the tree, hidden, once the tab is left.
    if shown(json!({"name": TEAM_INSTRUCTIONS_BLOCK, "limit": 3}))?.is_empty() {
        // If a FullScreenTeamSelection subtab (Set Pieces, Penalties, Opposition) is covering the
        // formation header, return to the overview tab (slot 0) first.
        if shown(json!({"name": SHAPE_AND_INSTRUCTIONS, "limit": 3}))?.is_empty()
            && let Some(bar) = shown(json!({"name": SECONDARY_TABS_LIST, "limit": 5}))?
                .into_iter()
                .next()
            && let Some(overview) =
                shown(json!({"type": "SIButton", "under": bar.path, "limit": 10}))?
                    .into_iter()
                    .next()
        {
            press(&overview)?;
            pause();
        }
        let btn = wait_for(step, "the team-instructions button showing", || {
            Ok(shown(json!({
                "name": TEAM_INSTRUCTIONS_BUTTON,
                "type": "SIButton",
                "limit": 5
            }))?
            .into_iter()
            .find(|el| el.under(SHAPE_AND_INSTRUCTIONS)))
        })?;
        press(&btn)?;
        wait_for(step, "TeamInstructionsBlock appearing", || {
            Ok(shown(json!({"name": TEAM_INSTRUCTIONS_BLOCK, "limit": 3}))?
                .into_iter()
                .next())
        })?;
        pause();
    }
    let block = find(json!({"name": TEAM_INSTRUCTIONS_BLOCK, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(step, "TeamInstructionsBlock is missing"))?;
    let pitch = find(json!({"name": TEAM_INSTRUCTIONS_PITCH, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(step, "TeamInstructionsPitch is missing"))?;
    Ok((block, pitch))
}

fn select_team_phase(pitch: &str, phase: &str) -> Result<(), ToolError> {
    let btn_name = match phase {
        "in_possession" => "IP",
        "out_of_possession" => "OOP",
        other => {
            return Err(ToolError::invalid(
                format!("phase {other:?} must be in_possession or out_of_possession"),
                "Pass phase as in_possession or out_of_possession.",
            ));
        }
    };
    let btn = find(json!({"name": btn_name, "type": "SIButton", "under": pitch, "limit": 2}))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            not_confirmed(
                "select phase",
                format!("TeamInstructionsPitch shows no {btn_name} button"),
            )
        })?;
    press(&btn)?;
    pause();
    Ok(())
}

fn read_team_tiles(
    block: &str,
) -> Result<Vec<(String, Option<Element>, Option<Element>)>, ToolError> {
    let names = shown(json!({"name": "name", "type": "SIText", "under": block, "limit": 40}))?;
    let lefts = find(json!({"name": "leftarrowbutton", "under": block, "limit": 40}))?;
    let rights = find(json!({"name": "rightarrowbutton", "under": block, "limit": 40}))?;
    let mut out = Vec::new();
    for (idx, name_el) in names.into_iter().enumerate() {
        let val = strip_markup(name_el.text.as_deref().unwrap_or_default());
        out.push((val, lefts.get(idx).cloned(), rights.get(idx).cloned()));
    }
    Ok(out)
}

fn read_tile_value(block: &str, index: usize) -> Result<String, ToolError> {
    let names = shown(json!({"name": "name", "type": "SIText", "under": block, "limit": 40}))?;
    Ok(names
        .get(index)
        .and_then(|el| el.text.as_deref())
        .map(strip_markup)
        .unwrap_or_default())
}

fn step_team_tile(
    block: &str,
    index: usize,
    btn: Option<&Element>,
    before: &str,
) -> Result<Option<String>, ToolError> {
    let Some(btn) = btn else {
        return Ok(None);
    };
    if !btn.enabled {
        return Ok(None);
    }
    press(btn)?;
    let (moved, after) = read_until(
        STEP_READS,
        || read_tile_value(block, index),
        |after| after != before,
    )?;
    Ok(moved.then_some(after))
}

/// The `game_team_instructions_read` tool: open `TeamInstructionsBlock` on
/// `FullScreenTeamSelection` and read all team instruction tiles for one or both phases.
pub fn team_instructions_read(arguments: &Value) -> ToolResult {
    let result = team_instructions_read_in(arguments);
    leave_team_instructions();
    result
}

fn team_instructions_read_in(arguments: &Value) -> ToolResult {
    let phase_arg = arguments
        .get("phase")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(p) = phase_arg
        && !["in_possession", "out_of_possession"].contains(&p)
    {
        return Err(ToolError::invalid(
            format!("phase {p:?} must be in_possession or out_of_possession"),
            "Pass phase as in_possession or out_of_possession, or omit it to read both.",
        ));
    }

    let (block, pitch) = ensure_team_instructions_open()?;
    let read_one = |phase: &str| -> Result<Vec<Value>, ToolError> {
        select_team_phase(&pitch, phase)?;
        let tiles = read_team_tiles(&block)?;
        Ok(tiles
            .into_iter()
            .enumerate()
            .map(|(index, (value, left, right))| {
                json!({
                    "index": index,
                    "value": value,
                    "editable": left.is_some() || right.is_some(),
                })
            })
            .collect())
    };

    let mut out = serde_json::Map::new();
    match phase_arg {
        Some("in_possession") => {
            let tiles = read_one("in_possession")?;
            out.insert("in_possession".into(), json!(tiles));
        }
        Some("out_of_possession") => {
            let tiles = read_one("out_of_possession")?;
            out.insert("out_of_possession".into(), json!(tiles));
        }
        None => {
            let ip = read_one("in_possession")?;
            let oop = read_one("out_of_possession")?;
            // Leave on in_possession by default.
            let _ = select_team_phase(&pitch, "in_possession");
            out.insert("in_possession".into(), json!(ip));
            out.insert("out_of_possession".into(), json!(oop));
        }
        Some(_) => unreachable!(),
    }
    Ok(Value::Object(out))
}

/// The `game_team_instructions_set` tool: step one team instruction tile (by `phase` and 0-based
/// `index` from `game_team_instructions_read`) to `value`, confirming by read-back.
pub fn team_instructions_set(arguments: &Value) -> ToolResult {
    let result = team_instructions_set_in(arguments);
    leave_team_instructions();
    result
}

fn team_instructions_set_in(arguments: &Value) -> ToolResult {
    let phase = arguments
        .get("phase")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|p| ["in_possession", "out_of_possession"].contains(p))
        .ok_or_else(|| {
            ToolError::invalid(
                "phase must be in_possession or out_of_possession",
                "Pass phase as in_possession or out_of_possession.",
            )
        })?;
    let index = arguments
        .get("index")
        .and_then(Value::as_u64)
        .map(|v| v as usize)
        .ok_or_else(|| {
            ToolError::invalid(
                "index must be a non-negative integer",
                "Call game_team_instructions_read to see each instruction tile's index.",
            )
        })?;
    let want_value = arguments
        .get("value")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "value must be a non-empty instruction label",
                "Pass value as the target label (for example \"Normal\", \"Mais lento\", \"Mais rápido\").",
            )
        })?;

    let (block, pitch) = ensure_team_instructions_open()?;
    select_team_phase(&pitch, phase)?;
    let tiles = read_team_tiles(&block)?;
    let Some((original, left, right)) = tiles.get(index).cloned() else {
        return Err(ToolError::invalid(
            format!(
                "tile index {index} is out of range for {phase} (0..{})",
                tiles.len()
            ),
            "Call game_team_instructions_read to see the valid tile indexes.",
        ));
    };

    let want_lower = want_value.to_lowercase();
    if original.to_lowercase() == want_lower {
        return Ok(json!({
            "confirmed": true,
            "changed": false,
            "phase": phase,
            "index": index,
            "before": original,
            "after": original,
        }));
    }

    let mut seen = vec![original.clone()];
    let mut current = original.clone();

    for _ in 0..MAX_STEP_CLICKS {
        let Some(next) = step_team_tile(&block, index, right.as_ref(), &current)? else {
            break;
        };
        current = next;
        if !seen.contains(&current) {
            seen.push(current.clone());
        }
        if current.to_lowercase() == want_lower {
            return Ok(json!({
                "confirmed": true,
                "changed": true,
                "phase": phase,
                "index": index,
                "before": original,
                "after": current,
            }));
        }
    }

    for _ in 0..(MAX_STEP_CLICKS * 2) {
        let Some(next) = step_team_tile(&block, index, left.as_ref(), &current)? else {
            break;
        };
        current = next;
        if !seen.contains(&current) {
            seen.push(current.clone());
        }
        if current.to_lowercase() == want_lower {
            return Ok(json!({
                "confirmed": true,
                "changed": true,
                "phase": phase,
                "index": index,
                "before": original,
                "after": current,
            }));
        }
    }

    // Restore original value on miss.
    for _ in 0..(MAX_STEP_CLICKS * 2) {
        if current == original {
            break;
        }
        let Some(next) = step_team_tile(&block, index, right.as_ref(), &current)? else {
            break;
        };
        current = next;
    }

    Err(ToolError::invalid(
        format!("{want_value:?} is not an option for {phase} tile {index}"),
        "Pass one of the listed options.",
    )
    .with_details(json!({
        "phase": phase,
        "index": index,
        "options": seen,
        "restored": current == original,
    })))
}

fn ensure_opposition_open() -> Result<(String, String), ToolError> {
    let step = "open opposition instructions";
    open_opposition_subtab(step)?;
    let root = find(json!({"name": OPPOSITION_TOOL, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(step, "OnThePitchOppositionInstructionsTool is missing"))?;
    let scroll = wait_for(
        step,
        "the opposition instructions table binding rows",
        || {
            for dd in shown(json!({"type": "SIDropdown", "under": root, "limit": 20}))? {
                if let Some(scroll) = scroll_of(&dd)? {
                    return Ok(Some(scroll));
                }
            }
            Ok(None)
        },
    )?;
    Ok((root, scroll))
}

fn opposition_field_index(instruction: &str) -> Result<usize, ToolError> {
    match instruction {
        "tight_marking" => Ok(0),
        "trigger_press" => Ok(1),
        "tackling" => Ok(2),
        "show_onto_foot" => Ok(3),
        other => Err(ToolError::invalid(
            format!("unknown opposition instruction {other:?}"),
            "Pass instruction as tight_marking, trigger_press, tackling or show_onto_foot.",
        )),
    }
}

/// The `game_opposition_instructions_read` tool: open `OnThePitchOppositionInstructionsTool`
/// (`FullScreenTeamSelection` -> "Instruções sobre Oponentes") and read every opponent player row
/// plus the assistant manager's advice.
pub fn opposition_instructions_read(_arguments: &Value) -> ToolResult {
    let (root, scroll) = ensure_opposition_open()?;
    let advisor = shown(json!({"name": "AdvisorName", "under": root, "limit": 2}))?
        .into_iter()
        .find_map(|el| el.text.map(|t| strip_markup(&t)));
    let advice = shown(json!({"name": "AdviceFeedbackString", "under": root, "limit": 2}))?
        .into_iter()
        .find_map(|el| el.text.map(|t| strip_markup(&t)));
    let advice_counter = shown(json!({"name": "AdviceCounter", "under": root, "limit": 2}))?
        .into_iter()
        .find_map(|el| el.text.map(|t| strip_markup(&t)));

    let mut seen: Vec<String> = Vec::new();
    let mut players: Vec<Value> = Vec::new();
    scan_list(&scroll, LIST_STEP, LIST_VIEWS, || {
        for el in shown(json!({"name": "primary-text", "under": scroll, "limit": 40}))? {
            let Some(name) = el
                .text
                .as_deref()
                .map(strip_markup)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if seen.iter().any(|s| s == &name) {
                continue;
            }
            let Some(row) = crate::game::registration::row_of(&scroll, &el.path) else {
                continue;
            };
            let dropdowns = shown(json!({"type": "SIDropdown", "under": row, "limit": 6}))?;
            if dropdowns.len() < 4 {
                continue;
            }
            let row_texts: Vec<String> =
                shown(json!({"type": "SIText", "under": row, "limit": 10}))?
                    .into_iter()
                    .filter_map(|t| t.text.map(|s| strip_markup(&s)))
                    .filter(|s| !s.is_empty() && s != &name)
                    .collect();
            seen.push(name.clone());
            players.push(json!({
                "player": name,
                "position": row_texts.first().cloned(),
                "rating": row_texts.get(1).cloned(),
                "editable": dropdowns.iter().all(|d| d.enabled),
            }));
        }
        Ok(None::<()>)
    })?;

    Ok(json!({
        "advisor": advisor,
        "advice": advice,
        "advice_counter": advice_counter,
        "count": players.len(),
        "players": players,
    }))
}

/// The `game_opposition_instructions_set` tool: find an opponent `player` on
/// `OnThePitchOppositionInstructionsTool`, open one of his four instruction dropdowns
/// (`tight_marking`, `trigger_press`, `tackling`, `show_onto_foot`) and select `value`.
pub fn opposition_instructions_set(arguments: &Value) -> ToolResult {
    let player_arg = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player must be a non-empty opponent player name",
                "Call game_opposition_instructions_read to see the opponent players.",
            )
        })?;
    let instruction = arguments
        .get("instruction")
        .and_then(Value::as_str)
        .map(str::trim)
        .ok_or_else(|| {
            ToolError::invalid(
                "instruction must be tight_marking, trigger_press, tackling or show_onto_foot",
                "Pass instruction as tight_marking, trigger_press, tackling or show_onto_foot.",
            )
        })?;
    let field_idx = opposition_field_index(instruction)?;
    let value_arg = arguments
        .get("value")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "value must be a non-empty dropdown option label",
                "Pass value as the option label (for example \"Sempre\", \"Nunca\", \"-\").",
            )
        })?;

    let (_root, scroll) = ensure_opposition_open()?;
    let found = scan_list(&scroll, LIST_STEP, LIST_VIEWS, || {
        for el in shown(json!({"name": "primary-text", "under": scroll, "limit": 40}))? {
            let Some(name) = el
                .text
                .as_deref()
                .map(strip_markup)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if !same_player(&name, player_arg) {
                continue;
            }
            if let Some(row) = crate::game::registration::row_of(&scroll, &el.path) {
                let dropdowns = shown(json!({"type": "SIDropdown", "under": row, "limit": 6}))?;
                if let Some(dd) = dropdowns.get(field_idx) {
                    return Ok(Some((name, dd.clone())));
                }
            }
        }
        Ok(None)
    })?;

    let Some((shown_name, dropdown)) = found else {
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!("no opponent row in OnThePitchOppositionInstructionsTool binds {player_arg:?}"),
            "Call game_opposition_instructions_read to see the opponent players.",
        ));
    };
    if !dropdown.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the {instruction} dropdown for {shown_name} is disabled"),
            "Check if opposition instructions are delegated to the assistant.",
        ));
    }

    press(&dropdown)?;
    let options = wait_for(
        OPPOSITION_TOOL,
        "the opposition instruction dropdown opening",
        || {
            let rows = shown(json!({"type": "DropdownRow", "limit": 20}))?;
            Ok((!rows.is_empty()).then_some(rows))
        },
    )?;
    let option_labels = labels(&options)?;
    let offered: Vec<String> = option_labels
        .iter()
        .flatten()
        .map(|t| strip_markup(t))
        .collect();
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
        .map(|(el, label)| (el, label.as_deref().map(strip_markup).unwrap_or_default()));

    let Some((option_el, picked_label)) = matched else {
        if let Some(first) = options.first() {
            let _ = press(first);
        }
        return Err(ToolError::invalid(
            format!("{value_arg:?} is not an option for {instruction} on {shown_name}"),
            "Pass one of the listed options.",
        )
        .with_details(json!({ "options": offered })));
    };

    press(option_el)?;
    pause();

    Ok(json!({
        "confirmed": true,
        "player": shown_name,
        "instruction": instruction,
        "value": picked_label,
        "options": offered,
    }))
}

const SET_PIECES_TOOL: &str = "OnThePitchSetPiecesTool";

pub(crate) fn open_set_pieces_tool() -> Result<String, ToolError> {
    open_team_selection_subtab(
        SET_PIECES_TOOL,
        SET_PIECES_TOOL,
        SET_PIECES_TAB_INDEX,
        &SET_PIECES_KEY,
    )?;
    let tool = find(json!({ "name": SET_PIECES_TOOL, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(SET_PIECES_TOOL, "OnThePitchSetPiecesTool not found"))?;
    // The starting-eleven preview hides the instruction rows and the delivery, aim and taker
    // fields (live 2026-12-04: the readers returned no slots and nulls), so turn it off first.
    set_preview(&tool, false)?;
    Ok(tool)
}

/// The "Mostrar 11 titular" / "Show Starting XI" switch above the pitch.
const PREVIEW_SWITCH: &str = "inputs-switch-toggle-default";
const PREVIEW_HOST: &str = "Container-PreviewButton";

fn preview_switch(tool: &str) -> Result<Option<Element>, ToolError> {
    Ok(
        // A generic template name: look past the hidden ones before filtering.
        find(json!({ "name": PREVIEW_SWITCH, "under": tool, "limit": 40 }))?
            .into_iter()
            .find(|el| el.shown && el.under(PREVIEW_HOST)),
    )
}

/// Whether the starting-eleven preview is on.
pub(crate) fn preview_on(tool: &str) -> Result<bool, ToolError> {
    Ok(preview_switch(tool)?.is_some_and(|el| el.value.as_deref() == Some("true")))
}

/// Turn the starting-eleven preview on or off and read the switch back. With no switch on
/// screen there is no preview to turn off.
pub(crate) fn set_preview(tool: &str, on: bool) -> Result<(), ToolError> {
    let Some(switch) = preview_switch(tool)? else {
        return if on {
            Err(not_confirmed(
                SET_PIECES_TOOL,
                "the Bolas Paradas screen shows no starting-eleven preview switch",
            ))
        } else {
            Ok(())
        };
    };
    if (switch.value.as_deref() == Some("true")) == on {
        return Ok(());
    }
    press(&switch)?;
    let (confirmed, _) = read_until(READ_BACK_TRIES, || preview_on(tool), |now| *now == on)?;
    if !confirmed {
        return Err(not_confirmed(
            SET_PIECES_TOOL,
            format!(
                "pressed the starting-eleven preview switch but it did not turn {}",
                if on { "on" } else { "off" }
            ),
        ));
    }
    Ok(())
}

fn read_set_pieces_state(root: &str) -> Result<Value, ToolError> {
    let texts = shown(json!({ "type": "SIText", "under": root, "limit": 120 }))?;
    // A segmented row's chosen segment is known by its button's class, not by the template
    // names its text sits under (live 2026-12-03: those named "Cantos para Dentro" the active
    // one while the game showed and used "Cantos para Fora").
    let active: Vec<String> = find(json!({ "type": "SIButton", "under": root, "limit": 80 }))?
        .into_iter()
        .filter(Element::is_active_segment)
        .map(|button| format!("{}/", button.path))
        .collect();
    let in_active = |t: &Element| active.iter().any(|prefix| t.path.starts_with(prefix));
    let mut set_piece_type: Option<String> = None;
    let mut scenario: Option<String> = None;
    let mut delivery: Option<String> = None;
    let mut taker: Option<String> = None;
    let mut aim_for: Option<String> = None;

    for t in texts {
        let Some(val) = t
            .text
            .as_deref()
            .map(strip_markup)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if t.under("SelectBar") && t.under("SelectionField") && set_piece_type.is_none() {
            set_piece_type = Some(val);
        } else if t.under("SelectBar") && in_active(&t) {
            scenario = Some(val);
        } else if t.under("deliveryvisible") && in_active(&t) {
            delivery = Some(val);
        } else if t.under("taker-button") && t.name.as_deref() == Some("label") {
            taker = Some(val);
        } else if t.under("aimfor") && t.under("SelectionField") {
            aim_for = Some(val);
        }
    }
    Ok(json!({
        "set_piece_type": set_piece_type,
        "scenario": scenario,
        "delivery": delivery,
        "taker": taker,
        "aim_for": aim_for,
    }))
}

/// The `game_set_pieces_manage` tool: open `OnThePitchSetPiecesTool` (Bolas Paradas), read the
/// active set-piece type, scenario, delivery, taker and aim target, and optionally change
/// `set_piece_type` (a type of the folder menu, as `choose_type_in` takes it), `scenario` (attacking/defending), `delivery`
/// (inswinging/outswinging) and/or `aim_for` (Misto, Curto, 1º Poste, 2º Poste, Centro, etc.).
pub fn set_pieces_manage(arguments: &Value) -> ToolResult {
    let want_type = arguments
        .get("set_piece_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_scenario = arguments
        .get("scenario")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(str::to_lowercase)
        .filter(|s| !s.is_empty());
    let want_delivery = arguments
        .get("delivery")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(str::to_lowercase)
        .filter(|s| !s.is_empty());
    let want_aim = arguments
        .get("aim_for")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let root = open_set_pieces_tool()?;
    refuse_delegated_set_pieces(&root)?;
    let before = read_set_pieces_state(&root)?;

    if want_type.is_none()
        && want_scenario.is_none()
        && want_delivery.is_none()
        && want_aim.is_none()
    {
        return Ok(json!({
            "changed": false,
            "state": before,
        }));
    }

    if let Some(sp_type) = want_type {
        // The type's label sits inside its dropdown; pressing the dropdown itself opens the
        // menu (live 2026-12-04: pressing the label after a folder was left open closed it).
        let label = shown(json!({ "type": "SIText", "under": root, "limit": 80 }))?
            .into_iter()
            .find(|t| t.under("SelectBar") && t.under("SelectionField"))
            .ok_or_else(|| not_confirmed(SET_PIECES_TOOL, "set piece type dropdown not found"))?;
        let dropdown = shown(json!({ "type": "SIDropdown", "under": root, "limit": 20 }))?
            .into_iter()
            .find(|dd| dd.contains(&label))
            .ok_or_else(|| not_confirmed(SET_PIECES_TOOL, "set piece type dropdown not found"))?;
        choose_type_in(&dropdown, sp_type, || {
            Ok(read_set_pieces_state(&root)?["set_piece_type"]
                .as_str()
                .map(str::to_string))
        })?;
        // Let scenario and delivery buttons update their enabled state for the new type (#85).
        pause();
    }

    let is_control_enabled = |text_el: &Element| -> Result<bool, ToolError> {
        if !text_el.enabled {
            return Ok(false);
        }
        let buttons = find(json!({ "type": "SIButton", "under": root, "limit": 60 }))?;
        if let Some(parent_btn) = buttons.iter().find(|b| b.contains(text_el)) {
            return Ok(parent_btn.enabled);
        }
        Ok(true)
    };

    if let Some(ref scen) = want_scenario {
        let anchor = match scen.as_str() {
            "attacking" | "ofensivo" => "attackingbuttonstylesetter",
            "defending" | "defensivo" => "defendingbuttonstylesetter",
            other => {
                return Err(ToolError::invalid(
                    format!("unknown scenario {other:?}"),
                    "Pass scenario as \"attacking\" or \"defending\".",
                ));
            }
        };
        if let Some(btn) = shown(json!({ "type": "SIText", "under": root, "limit": 80 }))?
            .into_iter()
            .find(|t| t.under(anchor))
        {
            if !is_control_enabled(&btn)? {
                return Err(refused(
                    format!("the {scen} scenario button is disabled for this set piece type"),
                    "Some set pieces (such as throw-ins) only support attacking routines; leave scenario out or pass \"attacking\".",
                ));
            }
            press(&btn)?;
            pause();
        }
    }

    if let Some(ref del) = want_delivery {
        let anchor = match del.as_str() {
            "inswinging" | "in" | "dentro" => "leftbuttonstylesetter",
            "outswinging" | "out" | "fora" => "rightbuttonstylesetter",
            other => {
                return Err(ToolError::invalid(
                    format!("unknown delivery {other:?}"),
                    "Pass delivery as \"inswinging\" or \"outswinging\".",
                ));
            }
        };
        if let Some(btn) = shown(json!({ "type": "SIText", "under": root, "limit": 100 }))?
            .into_iter()
            .find(|t| t.under("deliveryvisible") && t.under(anchor))
        {
            if !is_control_enabled(&btn)? {
                return Err(refused(
                    format!("the {del} delivery button is disabled for this set piece type"),
                    "This set piece does not allow changing delivery.",
                ));
            }
            press(&btn)?;
            pause();
        }
    }

    if let Some(aim) = want_aim {
        let dd = shown(json!({ "type": "SIText", "under": root, "limit": 120 }))?
            .into_iter()
            .find(|t| t.under("aimfor") && t.under("SelectionField"))
            .ok_or_else(|| not_confirmed(SET_PIECES_TOOL, "aim_for dropdown not found"))?;
        press(&dd)?;
        let menu = wait_for(SET_PIECES_TOOL, "aim_for dropdown opening", || {
            Ok(find(json!({ "name": "FloatingElement", "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let target_menu = format!("{}/{}", menu.path, menu.children - 1);
        let opts = shown(json!({ "type": "SIText", "under": target_menu, "limit": 20 }))?;
        let labels_shown: Vec<String> = opts
            .iter()
            .map(|t| t.text.as_deref().map(strip_markup).unwrap_or_default())
            .collect();
        let opt = match_aim_option(&labels_shown, aim)
            .and_then(|idx| opts.get(idx))
            .cloned()
            .ok_or_else(|| {
                let names = labels_shown
                    .iter()
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                ToolError::invalid(
                    format!("unknown aim_for {aim:?}"),
                    format!("Available options: {names}"),
                )
            })?;
        press(&opt)?;
        pause();
    }

    let after = read_set_pieces_state(&root)?;
    Ok(json!({
        "changed": after != before,
        "before": before,
        "after": after,
    }))
}

/// Match a caller-supplied `aim_for` label against the live dropdown options: exact live label
/// first, then canonical aliases resolved strictly through mapped `label_ids.rs` keys, then live
/// substring match.
fn match_aim_option(options: &[String], want: &str) -> Option<usize> {
    let q = want.trim().to_lowercase();
    if let Some(idx) = options.iter().position(|s| s.to_lowercase() == q) {
        return Some(idx);
    }
    let alias: Option<(&[&str], bool)> = match q.as_str() {
        "mixed" => Some((&["mixed"], false)),
        "short" => Some((&["curto"], false)),
        "near post" => Some((&["1º poste"], true)),
        "far post" => Some((&["2º poste"], true)),
        "centre" | "center" => Some((&["centro"], false)),
        _ => None,
    };
    if let Some((keys, contains)) = alias
        && let Some(idx) = options.iter().position(|s| {
            if contains {
                labels::contains_label(s, keys)
            } else {
                labels::is_label(s, keys)
            }
        })
    {
        return Some(idx);
    }
    options.iter().position(|s| s.to_lowercase().contains(&q))
}

const PENALTIES_TOOL: &str = "OnThePitchPenaltiesTool";
const TAKER_POPUP_CARD: &str = "SetPieceTakerPopupCard";

fn open_penalties_tool() -> Result<String, ToolError> {
    open_team_selection_subtab(
        PENALTIES_TOOL,
        PENALTIES_TOOL,
        PENALTIES_TAB_INDEX,
        &PENALTIES_KEY,
    )?;
    let root = wait_for(PENALTIES_TOOL, "OnThePitchPenaltiesTool showing", || {
        Ok(find(json!({ "name": PENALTIES_TOOL, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(PENALTIES_TOOL)))
    })?;
    Ok(root.path)
}

fn read_penalty_takers(rhs_path: &str) -> Result<Vec<(String, String, String)>, ToolError> {
    let texts = shown(json!({ "type": "SIText", "under": rhs_path, "limit": 80 }))?;
    let mut takers = Vec::new();
    for (i, el) in texts.iter().enumerate() {
        if el.name.as_deref() == Some("primary-text") && el.under("player-name-button-template") {
            let player = strip_markup(el.text.as_deref().unwrap_or_default());
            let rank = i
                .checked_sub(1)
                .and_then(|p| texts.get(p))
                .and_then(|t| t.text.as_deref())
                .map(strip_markup)
                .unwrap_or_default();
            // The row container is 11 levels above `primary-text` (or find common prefix with rank).
            let row_prefix = i
                .checked_sub(1)
                .and_then(|p| texts.get(p))
                .map(|r| {
                    let a: Vec<&str> = r.path.split('/').collect();
                    let b: Vec<&str> = el.path.split('/').collect();
                    let common = a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
                    a[..common].join("/")
                })
                .unwrap_or_default();
            takers.push((rank, player, row_prefix));
        }
    }
    Ok(takers)
}

/// The `game_penalties_manage` tool: open `OnThePitchPenaltiesTool` (`Penáltis` tab), read the
/// ranked penalty takers list, and optionally reorder or remove a taker (`move_up`, `move_down`,
/// or `remove`).
pub fn penalties_manage(arguments: &Value) -> ToolResult {
    let want_player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let root = open_penalties_tool()?;
    let rhs = wait_for(
        PENALTIES_TOOL,
        "RHSPanel on OnThePitchPenaltiesTool",
        || {
            Ok(
                find(json!({ "name": "RHSPanel", "under": root, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown),
            )
        },
    )?;

    let before_rows = read_penalty_takers(&rhs.path)?;
    let to_json = |rows: &[(String, String, String)]| -> Vec<Value> {
        rows.iter()
            .map(|(rank, player, _)| json!({ "rank": rank, "player": player }))
            .collect()
    };
    let before = to_json(&before_rows);

    let (Some(player_q), Some(act)) = (want_player, want_action) else {
        return Ok(json!({
            "changed": false,
            "takers": before,
            "note": "Pass `player` and `action` (add, move_up, move_down, remove) to add, reorder or remove a penalty taker.",
        }));
    };
    if act.eq_ignore_ascii_case("add") {
        return add_penalty_taker(
            &root,
            &rhs.path,
            &before_rows,
            player_q,
            confirmed(arguments),
        );
    }

    let ql = player_q.to_lowercase();
    let Some((_, matched_player, row_path)) = before_rows
        .iter()
        .find(|(_, p, _)| p.to_lowercase().contains(&ql))
        .cloned()
    else {
        return Err(ToolError::invalid(
            format!("no penalty taker matching {player_q:?}"),
            format!(
                "Current takers: {}",
                before_rows
                    .iter()
                    .map(|(_, p, _)| p.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    };

    let row_btns = shown(json!({ "type": "SIButton", "under": row_path, "limit": 10 }))?;
    let btn = match act.to_lowercase().as_str() {
        "move_up" | "up" => row_btns.into_iter().find(|b| b.under("upenabled")),
        "move_down" | "down" => row_btns.into_iter().find(|b| b.under("downenabled")),
        "remove" => row_btns
            .into_iter()
            .find(|b| !b.under("upenabled") && !b.under("downenabled")),
        other => {
            return Err(ToolError::invalid(
                format!("unknown penalty taker action {other:?}"),
                "Pass one of: move_up, move_down, remove.",
            ));
        }
    }
    .ok_or_else(|| {
        not_confirmed(
            PENALTIES_TOOL,
            format!("button for {act} not enabled/found on {matched_player}'s row"),
        )
    })?;

    let names: Vec<String> = before_rows.iter().map(|(_, p, _)| p.clone()).collect();
    let at = names.iter().position(|p| *p == matched_player).unwrap_or(0);
    let expected = expected_takers(&names, at, act);

    press(&btn)?;

    // The list rebinds after the press: a read mid-rebind shows some rows only (#185), and that
    // already differs from before. Wait for the whole list in the order the press gives.
    let (settled, after_rows) = read_until(
        READ_BACK_TRIES,
        || read_penalty_takers(&rhs.path),
        |rows| {
            expected
                .as_deref()
                .is_some_and(|want| shows_takers(rows, want))
        },
    )?;
    let after = to_json(&after_rows);
    if !settled {
        return Err(not_confirmed(
            PENALTIES_TOOL,
            format!("the takers list did not settle on the expected order after {act} on {matched_player}"),
        )
        .with_details(json!({
            "before": before,
            "expected": expected,
            "takers": after,
        })));
    }

    Ok(json!({
        "changed": after != before,
        "player": matched_player,
        "action": act,
        "before": before,
        "takers": after,
    }))
}

fn read_set_piece_takers_side(
    popup_path: &str,
    side_idx: usize,
) -> Result<Vec<(String, String, String)>, ToolError> {
    let rows = find(json!({ "name": "row-remapper", "under": popup_path, "limit": 40 }))?;
    let mut out = Vec::new();
    // Each row-remapper path ends with `.../2/<side_idx>/0/0/0/0/1/2/0/0/<row_idx>` (0 = left, 1 = right).
    let side_marker = format!("/2/{side_idx}/0/0/0/0/1/2/0/0/");
    for row in rows {
        if !row.shown || !row.path.contains(&side_marker) {
            continue;
        }
        let texts = shown(json!({ "type": "SIText", "under": row.path, "limit": 10 }))?;
        let player = texts
            .iter()
            .find(|t| t.name.as_deref() == Some("primary-text"))
            .and_then(|t| t.text.as_deref())
            .map(strip_markup);
        let rank = texts
            .first()
            .and_then(|t| t.text.as_deref())
            .map(strip_markup)
            .unwrap_or_default();
        if let Some(p) = player {
            out.push((rank, p, row.path));
        }
    }
    Ok(out)
}

/// Decide whether a missing `taker-button` is an expected refusal (defending routine or throw-in
/// layout) or a late/undrawn screen (`not_confirmed`), using the live routine binding
/// (`SetPieceScenario`, `SetPieceTaker`) and category-header presence independently of
/// `taker-button` (#85).
fn classify_missing_taker_button(
    state: &Value,
    routine: Option<&Value>,
    has_category_headers: bool,
) -> ToolError {
    let scenario_code = routine
        .and_then(|r| r.get("SetPieceScenario"))
        .and_then(Value::as_i64);
    let has_bound_taker = routine
        .and_then(|r| r.get("SetPieceTaker"))
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty() && !s.contains("NullReference"));

    // Attacking corner/free-kick: scenario == 1, A/C/D category headers present, and bound taker
    // non-null -> the button should exist, so a missing button is a late/undrawn screen.
    if scenario_code == Some(1) && has_category_headers && has_bound_taker {
        return not_confirmed(
            SET_PIECES_TOOL,
            format!(
                "the attacking {} routine binds a taker but taker-button did not appear on screen",
                state["set_piece_type"].as_str().unwrap_or("set-piece")
            ),
        );
    }
    if !state["taker"].is_null() {
        return not_confirmed(
            SET_PIECES_TOOL,
            format!(
                "the Bolas Paradas screen names the taker {} but shows no takers button",
                state["taker"]
            ),
        );
    }
    let reason = if scenario_code == Some(2) {
        "defending routines have no takers"
    } else if !has_category_headers {
        "throw-ins show no takers button on the Bolas Paradas screen"
    } else {
        "this set piece shows no takers"
    };
    ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        format!(
            "the Bolas Paradas screen shows no takers for {} ({}): {reason}",
            state["set_piece_type"].as_str().unwrap_or("this set piece"),
            state["scenario"].as_str().unwrap_or("scenario not read"),
        ),
        "Pass set_piece_type as a corner or free kick type (attacking scenario); throw-ins and defending routines have no takers here.",
    )
    .with_details(json!({
        "set_piece_type": state["set_piece_type"],
        "scenario": state["scenario"],
    }))
}

/// Open `SetPieceTakerPopupCard` from the Bolas Paradas screen, unless it is already open.
fn open_taker_popup() -> Result<Element, ToolError> {
    if !open_panels()?.iter().any(|p| p == TAKER_POPUP_CARD) {
        let sp_root = open_set_pieces_tool()?;
        refuse_delegated_set_pieces(&sp_root)?;
        let taker_btn = poll_for(READ_BACK_TRIES, || {
            Ok(
                shown(json!({ "type": "SIText", "under": sp_root, "limit": 80 }))?
                    .into_iter()
                    .find(|el| el.under("taker-button") && el.name.as_deref() == Some("label")),
            )
        })?;
        // Live 2026-12-04/05: throw-ins (no category headers) and defending routines
        // (SetPieceScenario == 2, NullReference taker) genuinely have no taker-button, whereas an
        // attacking corner/free-kick binds a PersonReference taker and category headers, so a
        // missing button there fails as not_confirmed instead of a false "no takers" refusal.
        let Some(taker_btn) = taker_btn else {
            let state = read_set_pieces_state(&sp_root)?;
            let routine = crate::game::set_piece_routines::read_routine_binding()?;
            let has_headers = crate::game::set_piece_routines::has_category_headers()?;
            return Err(classify_missing_taker_button(
                &state,
                routine.as_ref(),
                has_headers,
            ));
        };
        press(&taker_btn)?;
        wait_for_panel(TAKER_POPUP_CARD, TAKER_POPUP_CARD)?;
        pause();
    }
    wait_for(TAKER_POPUP_CARD, "SetPieceTakerPopupCard showing", || {
        Ok(find(json!({ "name": TAKER_POPUP_CARD, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(TAKER_POPUP_CARD)))
    })
}

/// Close the takers popup by its close button and wait for the panel to go.
fn close_taker_popup(popup: &str) -> Result<(), ToolError> {
    let button = shown(json!({ "type": "SIButton", "under": popup, "limit": 200 }))?
        .into_iter()
        .find(|el| el.under("close-button"))
        .ok_or_else(|| not_confirmed(TAKER_POPUP_CARD, "the takers popup shows no close button"))?;
    press(&button)?;
    wait_for_panel_closed(TAKER_POPUP_CARD, TAKER_POPUP_CARD)
}

/// The `game_set_piece_takers_manage` tool: open `SetPieceTakerPopupCard` (from
/// `OnThePitchSetPiecesTool` -> `taker-button`), optionally switch `set_piece_type`, read left
/// and right foot takers, and optionally reorder or remove a taker (`move_up`, `move_down`,
/// `remove`).
pub fn set_piece_takers_manage(arguments: &Value) -> ToolResult {
    let want_type = arguments
        .get("set_piece_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_side = arguments
        .get("side")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // The popup's takers do not follow a type change made while it is open: live 2026-12-04,
    // its own dropdown switched to Cantos showed "Cantos" over Largo's takers and an add went to
    // Largo, and with the popup left open on Largo a switch of the Bolas Paradas screen to Cantos
    // showed Largo's takers under the label Cantos. The popup opens on the screen's type with
    // that type's takers, so every call closes an open popup, sets or reads the type on the
    // screen, reopens the popup and checks it shows that type.
    if let Some(open) = find(json!({ "name": TAKER_POPUP_CARD, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
    {
        close_taker_popup(&open.path)?;
    }
    let sp_root = open_set_pieces_tool()?;
    refuse_delegated_set_pieces(&sp_root)?;
    // Live 2026-12-04, just after taking control through the set-piece wizard, the screen read
    // no type at first and showed it a moment later.
    let screen_type = poll_for(WAIT_TRIES, || {
        Ok(read_set_pieces_state(&sp_root)?["set_piece_type"]
            .as_str()
            .map(str::to_string))
    })?;
    let chosen = match want_type {
        // Takers belong to the attacking side; the defending screen shows none.
        Some(sp_type) if screen_type.is_some() => {
            let screen =
                set_pieces_manage(&json!({ "set_piece_type": sp_type, "scenario": "attacking" }))?;
            screen
                .get("after")
                .unwrap_or(&screen["state"])
                .get("set_piece_type")
                .and_then(Value::as_str)
                .map(str::to_string)
        }
        _ => screen_type,
    }
    .ok_or_else(|| {
        not_confirmed(
            TYPE_STEP,
            "the Bolas Paradas screen shows no set piece type",
        )
    })?;
    let popup = open_taker_popup()?;
    let shown_type = shown_set_piece_type(&popup.path)?;
    if !shown_type
        .as_deref()
        .is_some_and(|s| same_label(s, &chosen))
    {
        return Err(not_confirmed(
            TYPE_STEP,
            format!(
                "the takers popup opened on {shown_type:?} with the screen on {chosen:?}; nothing was changed"
            ),
        ));
    }
    let chosen_type = want_type.map(|_| chosen);

    let current_type = shown_set_piece_type(&popup.path)?;

    let left_before = read_set_piece_takers_side(&popup.path, 0)?;
    let right_before = read_set_piece_takers_side(&popup.path, 1)?;
    let to_json = |rows: &[(String, String, String)]| -> Vec<Value> {
        rows.iter()
            .map(|(rank, player, _)| json!({ "rank": rank, "player": player }))
            .collect()
    };

    let (Some(player_q), Some(act)) = (want_player, want_action) else {
        return Ok(json!({
            "changed": false,
            "set_piece_type": current_type,
            "left_foot": to_json(&left_before),
            "right_foot": to_json(&right_before),
            "note": "Pass `player` and `action` (add, move_up, move_down, remove) and `side` (left/right, or both for add) to edit takers.",
        }));
    };
    if act.eq_ignore_ascii_case("add") {
        let feet = Feet::parse(want_side)?;
        if let Some(wanted) = chosen_type.as_deref()
            && !current_type
                .as_deref()
                .is_some_and(|shown| same_label(shown, wanted))
        {
            return Err(ToolError::invalid(
                format!(
                    "the popup shows {current_type:?} after asking for set piece type {wanted:?}; nothing was added"
                ),
                "Pass set_piece_type as one of the types the menu lists, e.g. Cantos or Livres / Largo.",
            ));
        }
        let takers = SetPieceTakers {
            popup: &popup.path,
            set_piece_type: current_type,
            left: &left_before,
            right: &right_before,
        };
        return add_set_piece_taker(&takers, player_q, feet, confirmed(arguments));
    }

    let ql = player_q.to_lowercase();
    let search_left =
        want_side.is_none() || want_side.is_some_and(|s| s.eq_ignore_ascii_case("left"));
    let search_right =
        want_side.is_none() || want_side.is_some_and(|s| s.eq_ignore_ascii_case("right"));

    let matched = (if search_left {
        left_before
            .iter()
            .find(|(_, p, _)| p.to_lowercase().contains(&ql))
            .map(|(_, p, path)| ("left", p.clone(), path.clone()))
    } else {
        None
    })
    .or_else(|| {
        if search_right {
            right_before
                .iter()
                .find(|(_, p, _)| p.to_lowercase().contains(&ql))
                .map(|(_, p, path)| ("right", p.clone(), path.clone()))
        } else {
            None
        }
    });

    let Some((matched_side, matched_player, row_path)) = matched else {
        return Err(ToolError::invalid(
            format!("no set piece taker matching {player_q:?}"),
            "Call game_set_piece_takers_manage without action to list current left/right takers.",
        )
        .with_details(json!({
            "set_piece_type": current_type,
            "left_foot": to_json(&left_before),
            "right_foot": to_json(&right_before),
        })));
    };

    let row_btns = shown(json!({ "type": "SIButton", "under": row_path, "limit": 10 }))?;
    // In each row-remapper: [0] = move up, [1] = move down, [2] = remove.
    let btn = match act.to_lowercase().as_str() {
        "move_up" | "up" => row_btns.first().cloned(),
        "move_down" | "down" => row_btns.get(1).cloned(),
        "remove" => row_btns.last().cloned(),
        other => {
            return Err(ToolError::invalid(
                format!("unknown set piece taker action {other:?}"),
                "Pass one of: move_up, move_down, remove.",
            ));
        }
    }
    .ok_or_else(|| {
        not_confirmed(
            TAKER_POPUP_CARD,
            format!("button for {act} not found on {matched_player}'s row"),
        )
    })?;

    press(&btn)?;

    let (_, (left_after, right_after)) = read_until(
        READ_BACK_TRIES,
        || {
            Ok((
                read_set_piece_takers_side(&popup.path, 0)?,
                read_set_piece_takers_side(&popup.path, 1)?,
            ))
        },
        |(left, right)| {
            to_json(left) != to_json(&left_before) || to_json(right) != to_json(&right_before)
        },
    )?;

    Ok(json!({
        "changed": to_json(&left_after) != to_json(&left_before)
            || to_json(&right_after) != to_json(&right_before),
        "set_piece_type": current_type,
        "side": matched_side,
        "player": matched_player,
        "action": act,
        "left_foot": to_json(&left_after),
        "right_foot": to_json(&right_after),
    }))
}

// ---- adding a taker ----
//
// Both taker screens list the squad in their `LHSPanel`: one row per player (a
// `streamed-table__row`), each with a selection cell. Pressing a cell selects that row and only
// that row (`StreamedListView.SetListSelection`); pressing it again keeps it selected, so the
// selection cannot be cleared. The add buttons below the list add the selected row (live
// 2026-12-04).

/// The class every row of a taker screen's player list carries.
const LIST_ROW_CLASS: &str = "streamed-table__row";
/// The template a row's player link sits in.
const PLAYER_LINK_TEMPLATE: &str = "player-name-button-template";
/// The panel holding a taker screen's player list and its add buttons.
const LIST_PANEL: &str = "LHSPanel";
/// The penalty list's add button ("Adicionar à área de marcadores de penáltis") sits in this.
const ADD_BUTTONS: &str = "Buttons";
/// The set piece popup's add buttons: to the left-footed takers, the right-footed, or both.
const ADD_LEFT_BUTTON: &str = "AddToLeftFootTakersButton";
const ADD_RIGHT_BUTTON: &str = "AddToRightFootTakersButton";
const ADD_BOTH_ENABLED: &str = "CanAddToBothEnabled";
/// Shown on the set pieces screen in place of the routines while a staff member is responsible
/// for them ("As suas rotinas nos lances de bolas paradas estão a ser geridas…").
const SET_PIECE_RESPONSIBILITY: &str = "SetPieceResponsibilitiesSelection";
const ASSIGNABLE_STAFF: &str = "AssignableStaff";
const SELECTION_KEPT: &str = "The list keeps the player selected: the game offers no way to clear a selection, and a selection adds nothing by itself.";

type Takers = [(String, String, String)];

fn taker_names(rows: &Takers) -> Vec<Value> {
    rows.iter()
        .map(|(rank, player, _)| json!({ "rank": rank, "player": player }))
        .collect()
}

fn lists(rows: &Takers, player: &str) -> bool {
    rows.iter().any(|(_, shown, _)| same_player(shown, player))
}

/// The takers' names in the order a press of `act` on the taker at `at` leaves them: `None` for
/// an action this list does not take.
fn expected_takers(names: &[String], at: usize, act: &str) -> Option<Vec<String>> {
    let mut out = names.to_vec();
    match act.to_lowercase().as_str() {
        "move_up" | "up" if at > 0 && at < out.len() => out.swap(at - 1, at),
        "move_down" | "down" if at + 1 < out.len() => out.swap(at, at + 1),
        "remove" if at < out.len() => {
            out.remove(at);
        }
        _ => return None,
    }
    Some(out)
}

/// Whether the takers read are exactly `want`, in order: a list caught mid-rebind shows some
/// rows only (#185).
fn shows_takers(rows: &Takers, want: &[String]) -> bool {
    rows.len() == want.len()
        && rows
            .iter()
            .zip(want)
            .all(|((_, shown, _), want)| shown == want)
}

/// Whether an add has settled: `added` is listed and so is every taker from `before`, so a read
/// mid-rebind, which shows some rows only, is never taken (#185).
fn add_settled(rows: &Takers, before: &Takers, added: &str) -> bool {
    rows.len() > before.len()
        && lists(rows, added)
        && before.iter().all(|(_, player, _)| lists(rows, player))
}

/// One row of a taker screen's player list: the name its link shows, its selection cell, whether
/// it is selected, and whether it is enabled (the penalty list greys out its takers).
#[derive(Debug, Clone, Default, PartialEq)]
struct ListRow {
    name: String,
    cell: String,
    selected: bool,
    enabled: bool,
}

/// The player list's rows, read in five finds rather than several per row.
fn list_rows(list: &str) -> Result<Vec<ListRow>, ToolError> {
    let all = |kind: &str| find(json!({ "type": kind, "under": list, "limit": 200 }));
    let rows: Vec<Element> = all("BindingRoot")?
        .into_iter()
        .filter(|row| row.shown && row.classes.iter().any(|c| c == LIST_ROW_CLASS))
        .collect();
    let cells = all("SelectionCell")?;
    let mut toggles = all("ExpandedToggle")?;
    toggles.extend(all("Toggle")?);
    let names = find(json!({ "name": "primary-text", "under": list, "limit": 200 }))?;
    Ok(rows_from(&rows, &cells, &toggles, &names))
}

fn rows_from(
    rows: &[Element],
    cells: &[Element],
    toggles: &[Element],
    names: &[Element],
) -> Vec<ListRow> {
    let inside = |row: &Element, element: &Element| {
        element
            .path
            .strip_prefix(&row.path)
            .is_some_and(|rest| rest.starts_with('/'))
    };
    rows.iter()
        .filter_map(|row| {
            let link = names
                .iter()
                .find(|text| inside(row, text) && text.under(PLAYER_LINK_TEMPLATE))?;
            Some(ListRow {
                name: plain(link)?,
                cell: cells.iter().find(|cell| inside(row, cell))?.path.clone(),
                selected: toggles
                    .iter()
                    .any(|toggle| inside(row, toggle) && toggle.value.as_deref() == Some("true")),
                enabled: link.enabled,
            })
        })
        .collect()
}

/// The one row naming `player`, by [`same_player`]: none or several is an error listing what the
/// list shows.
fn row_for(rows: &[ListRow], player: &str) -> Result<ListRow, ToolError> {
    let hits: Vec<&ListRow> = rows
        .iter()
        .filter(|row| same_player(&row.name, player))
        .collect();
    let joined = |rows: &[&ListRow]| {
        rows.iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    match hits.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(ToolError::invalid(
            format!("the player list shows no {player:?}"),
            format!(
                "Pass a full name as the list shows it: {}.",
                joined(&rows.iter().collect::<Vec<_>>())
            ),
        )),
        many => Err(ToolError::invalid(
            format!(
                "{player:?} names {} players in the list: {}",
                many.len(),
                joined(many)
            ),
            "Pass the player's full name.",
        )),
    }
}

/// The names of the selected rows.
fn selected(rows: &[ListRow]) -> Vec<&str> {
    rows.iter()
        .filter(|row| row.selected)
        .map(|row| row.name.as_str())
        .collect()
}

/// Select `player`'s row in the list under `list` and read the list back until that row is the only
/// row selected.
fn select_row(step: &str, list: &str, player: &str) -> Result<ListRow, ToolError> {
    let row = row_for(&list_rows(list)?, player)?;
    if !row.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{}'s row is greyed out in the player list", row.name),
            "The game does not let this player be added here.",
        ));
    }
    crate::game::bridge::ui_press(&row.cell, None, false)?;
    let (held, rows) = read_until(
        READ_BACK_TRIES,
        || list_rows(list),
        |rows| selected(rows) == [row.name.as_str()],
    )?;
    if !held {
        return Err(not_confirmed(
            step,
            format!(
                "{} was pressed in the player list, which then showed {:?} selected",
                row.name,
                selected(&rows)
            ),
        ));
    }
    Ok(row)
}

/// Check, right before an add, that the list still has only `row` selected.
fn still_selected(step: &str, list: &str, row: &ListRow) -> Result<(), ToolError> {
    let rows = list_rows(list)?;
    if selected(&rows) == [row.name.as_str()] {
        return Ok(());
    }
    Err(not_confirmed(
        step,
        format!(
            "before adding {}, the player list showed {:?} selected; nothing was added",
            row.name,
            selected(&rows)
        ),
    ))
}

/// The panel holding the player list under `root`.
fn list_panel(step: &str, root: &str) -> Result<String, ToolError> {
    wait_for(step, "the player list (LHSPanel)", || {
        Ok(
            find(json!({ "name": LIST_PANEL, "under": root, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown)
                .map(|el| el.path),
        )
    })
}

/// Whether `arguments` carry `confirm: true`.
fn confirmed(arguments: &Value) -> bool {
    arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn refused(what: String, next_step: &str) -> ToolError {
    ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        what,
        next_step,
    )
}

/// `game_penalties_manage` with `action: add`.
fn add_penalty_taker(
    root: &str,
    rhs: &str,
    before: &Takers,
    player: &str,
    confirm: bool,
) -> ToolResult {
    if let Some((_, taker, _)) = before.iter().find(|(_, p, _)| same_player(p, player)) {
        return Err(refused(
            format!("{taker} is already a penalty taker"),
            "Use move_up or move_down to change the taker's place.",
        )
        .with_details(json!({ "takers": taker_names(before) })));
    }
    let list = list_panel(PENALTIES_TOOL, root)?;
    let row = select_row(PENALTIES_TOOL, &list, player)?;
    let button = shown(json!({ "type": "SIButton", "under": list, "limit": 200 }))?
        .into_iter()
        .find(|button| button.under(ADD_BUTTONS))
        .ok_or_else(|| not_confirmed(PENALTIES_TOOL, "the player list shows no add button"))?;
    if !confirm {
        return Ok(json!({
            "changed": false,
            "action": "add",
            "player": row.name,
            "add_enabled": button.enabled,
            "takers": taker_names(before),
            "note": format!("Nothing was added: pass apply: true to add the player. {SELECTION_KEPT}"),
        }));
    }
    if !button.enabled {
        return Err(refused(
            format!("with {} selected, the add button is greyed out", row.name),
            "The game does not let this player be added to the penalty takers now.",
        ));
    }
    still_selected(PENALTIES_TOOL, &list, &row)?;
    press(&button)?;
    let (added, after) = read_until(
        READ_BACK_TRIES,
        || read_penalty_takers(rhs),
        |rows| add_settled(rows, before, &row.name),
    )?;
    if !added {
        // A list that never came back whole is not passed off as the takers, nor is `before`:
        // the read says whether the player showed at all.
        let listed = lists(&after, &row.name);
        return Err(not_confirmed(
            PENALTIES_TOOL,
            if listed {
                format!(
                    "{} shows among the takers, but the list never settled with every earlier taker",
                    row.name
                )
            } else {
                format!(
                    "the add button was pressed with {} selected, but the takers do not list the player",
                    row.name
                )
            },
        )
        .with_details(json!({
            "player_listed": listed,
            "before": taker_names(before),
            "takers": taker_names(&after),
        })));
    }
    Ok(json!({
        "changed": true,
        "action": "add",
        "player": row.name,
        "before": taker_names(before),
        "takers": taker_names(&after),
    }))
}

/// The foot lists a set piece add goes to.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Feet {
    Left,
    Right,
    Both,
}

impl Feet {
    fn parse(side: Option<&str>) -> Result<Self, ToolError> {
        match side.map(str::to_lowercase).as_deref() {
            Some("left") => Ok(Self::Left),
            Some("right") => Ok(Self::Right),
            Some("both") => Ok(Self::Both),
            _ => Err(ToolError::invalid(
                "adding a set piece taker needs `side`: left, right or both",
                "Pass side: left, right or both.",
            )),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Both => "both",
        }
    }

    /// Whether `player` is in every list this add goes to.
    fn holds(self, left: &Takers, right: &Takers, player: &str) -> bool {
        (self == Self::Right || lists(left, player)) && (self == Self::Left || lists(right, player))
    }
}

/// The popup's add button for `feet`.
fn set_piece_add_button(popup: &str, feet: Feet) -> Result<Element, ToolError> {
    shown(json!({ "type": "SIButton", "under": popup, "limit": 200 }))?
        .into_iter()
        .find(|button| match feet {
            Feet::Left => button.name.as_deref() == Some(ADD_LEFT_BUTTON),
            Feet::Right => button.name.as_deref() == Some(ADD_RIGHT_BUTTON),
            Feet::Both => button.under(ADD_BOTH_ENABLED),
        })
        .ok_or_else(|| {
            not_confirmed(
                TAKER_POPUP_CARD,
                format!("the popup shows no add button for {}", feet.key()),
            )
        })
}

/// What a set piece add works on: the popup, the type it shows and the takers before.
struct SetPieceTakers<'a> {
    popup: &'a str,
    set_piece_type: Option<String>,
    left: &'a Takers,
    right: &'a Takers,
}

/// `game_set_piece_takers_manage` with `action: add`.
fn add_set_piece_taker(
    takers: &SetPieceTakers,
    player: &str,
    feet: Feet,
    confirm: bool,
) -> ToolResult {
    let SetPieceTakers {
        popup,
        set_piece_type,
        left: left_before,
        right: right_before,
    } = takers;
    if feet.holds(left_before, right_before, player) {
        return Err(refused(
            format!("{player} is already among the {} takers", feet.key()),
            "Use move_up or move_down to change the taker's place.",
        )
        .with_details(json!({
            "left_foot": taker_names(left_before),
            "right_foot": taker_names(right_before),
        })));
    }
    let list = list_panel(TAKER_POPUP_CARD, popup)?;
    let row = select_row(TAKER_POPUP_CARD, &list, player)?;
    let button = set_piece_add_button(popup, feet)?;
    if !confirm {
        return Ok(json!({
            "changed": false,
            "action": "add",
            "set_piece_type": set_piece_type,
            "side": feet.key(),
            "player": row.name,
            "add_enabled": button.enabled,
            "left_foot": taker_names(left_before),
            "right_foot": taker_names(right_before),
            "note": format!("Nothing was added: pass apply: true to add the player. {SELECTION_KEPT}"),
        }));
    }
    if !button.enabled {
        return Err(refused(
            format!(
                "with {} selected, the add button for {} is greyed out",
                row.name,
                feet.key()
            ),
            "The game does not let this player be added there now.",
        ));
    }
    still_selected(TAKER_POPUP_CARD, &list, &row)?;
    press(&button)?;
    let (added, (left, right)) = read_until(
        READ_BACK_TRIES,
        || {
            Ok((
                read_set_piece_takers_side(popup, 0)?,
                read_set_piece_takers_side(popup, 1)?,
            ))
        },
        |(left, right)| feet.holds(left, right, &row.name),
    )?;
    if !added {
        return Err(not_confirmed(
            TAKER_POPUP_CARD,
            format!(
                "the add button for {} was pressed with {} selected, but the takers do not list the player there",
                feet.key(),
                row.name
            ),
        )
        .with_details(json!({ "left_foot": taker_names(&left), "right_foot": taker_names(&right) })));
    }
    Ok(json!({
        "changed": true,
        "action": "add",
        "set_piece_type": set_piece_type,
        "side": feet.key(),
        "player": row.name,
        "left_foot": taker_names(&left),
        "right_foot": taker_names(&right),
    }))
}

/// What the Bolas Paradas screen shows: the view naming the staff member responsible for set
/// pieces, the set-piece wizard, or the editor with a set piece type.
pub(crate) enum SetPiecesScreen {
    /// Set pieces are delegated: who to, and the Take Control button when shown.
    Delegated {
        staff: Option<String>,
        take_control: Option<Element>,
    },
    /// Control was taken and the wizard is not finished (live 2026-12-04: it stays open, on the
    /// same step, after leaving the screen and coming back).
    Wizard,
    /// The editor, with its state as `game_set_pieces_manage` reads it.
    Editor(Value),
}

/// The wizard that taking control of set pieces opens.
pub(crate) const SET_PIECE_WIZARD: &str = "SetPieceWizard";
const TAKE_CONTROL: &str = "TakeControlSetter";

fn read_set_pieces_screen(root: &str) -> Result<Option<SetPiecesScreen>, ToolError> {
    if let Some(view) =
        shown(json!({ "name": SET_PIECE_RESPONSIBILITY, "under": root, "limit": 3 }))?
            .into_iter()
            .next()
    {
        let staff = shown(json!({ "type": "SIText", "under": view.path }))?
            .into_iter()
            .find(|text| text.under(ASSIGNABLE_STAFF) && text.name.as_deref() == Some("Name"))
            .and_then(|text| plain(&text));
        let take_control = shown(json!({ "type": "SIButton", "under": view.path }))?
            .into_iter()
            .find(|button| button.under(TAKE_CONTROL));
        return Ok(Some(SetPiecesScreen::Delegated {
            staff,
            take_control,
        }));
    }
    if let Some(wizard) = shown(json!({ "name": SET_PIECE_WIZARD, "limit": 3 }))?
        .into_iter()
        .next()
    {
        // After the last step the wizard stays on screen for a few seconds with only "Creating
        // Set Piece Routines" and no button, then hides (live 2026-12-04): not a state yet. No
        // limit: the find counts the wizard's hidden buttons and radios (three of each then).
        let choices = !shown(json!({ "type": "SIRadioButton", "under": wizard.path }))?.is_empty();
        let buttons = shown(json!({ "type": "SIButton", "under": wizard.path }))?
            .iter()
            .any(|button| button.enabled);
        return Ok((choices || buttons).then_some(SetPiecesScreen::Wizard));
    }
    let state = read_set_pieces_state(root)?;
    Ok(state["set_piece_type"]
        .is_string()
        .then_some(SetPiecesScreen::Editor(state)))
}

/// Wait until the Bolas Paradas screen shows one of its three states. Each is told by what it
/// shows, never by the others missing: just after the wizard the screen showed no type for a
/// moment (live 2026-12-04).
pub(crate) fn wait_set_pieces_screen(root: &str) -> Result<SetPiecesScreen, ToolError> {
    poll_for(WAIT_TRIES, || read_set_pieces_screen(root))?.ok_or_else(|| {
        not_confirmed(
            SET_PIECES_TOOL,
            "the Bolas Paradas screen shows neither the editor, the set-piece wizard nor the staff member responsible",
        )
    })
}

/// Refuse unless the Bolas Paradas screen shows the editor: while a staff member is responsible
/// for set pieces it shows who instead of the routines and the taker button, and after taking
/// control it shows the wizard until that is finished. `game_set_pieces_setup` takes control
/// and walks the wizard.
pub(crate) fn refuse_delegated_set_pieces(root: &str) -> Result<(), ToolError> {
    match wait_set_pieces_screen(root)? {
        SetPiecesScreen::Editor(_) => Ok(()),
        SetPiecesScreen::Delegated { staff, .. } => Err(refused(
            format!(
                "set pieces are delegated to {}, so the screen shows no routines or takers",
                staff.as_deref().unwrap_or("a staff member")
            ),
            "Take control first: game_set_pieces_setup previews by default. With apply: true it presses Take Control (TakeControlSetter) and walks the set-piece wizard with the staff's suggestions.",
        )
        .with_details(json!({ "responsible": staff }))),
        SetPiecesScreen::Wizard => Err(refused(
            "the set-piece wizard is open: control of set pieces was taken and the wizard not finished, so the screen shows no routines or takers".to_string(),
            "Run game_set_pieces_setup to finish the wizard.",
        )
        .with_details(json!({ "wizard_open": true }))),
    }
}

/// The text the takers popup shows for its set piece type.
const TYPE_TEXT: &str = "SetPieceTypeDropdownText";
/// A menu row holding a nested list: "Livres" and "Lançamentos" are folders of types.
const TYPE_FOLDER: &str = "ChildDropdown";
/// What may part a folder from the type in `set_piece_type`: "Livres / Largo".
const TYPE_SEPARATORS: [char; 3] = ['/', '>', '›'];
const TYPE_STEP: &str = "set_piece_type";

/// `set_piece_type` as its folder, when it names one, and its type.
fn split_type(want: &str) -> (Option<&str>, &str) {
    match want.split_once(TYPE_SEPARATORS) {
        Some((folder, leaf)) => (Some(folder.trim()), leaf.trim()),
        None => (None, want.trim()),
    }
}

fn same_label(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The set piece type the popup shows.
fn shown_set_piece_type(popup: &str) -> Result<Option<String>, ToolError> {
    Ok(
        shown(json!({ "name": TYPE_TEXT, "under": popup, "limit": 3 }))?
            .into_iter()
            .find_map(|el| plain(&el)),
    )
}

/// The type menu, while it is open.
/// The open set piece type menu: the floating element holding the type folders. A tooltip is a
/// floating element too (live 2026-12-04: the Criadores header's tip was taken for the menu).
fn open_type_menu() -> Result<Option<Element>, ToolError> {
    for host in find(json!({ "name": "FloatingElement", "limit": 5 }))? {
        if host.shown
            && host.children > 0
            && !shown(json!({ "name": TYPE_FOLDER, "under": host.path, "limit": 20 }))?.is_empty()
        {
            return Ok(Some(host));
        }
    }
    Ok(None)
}

/// One row of a menu level: its label, the text to press, and its folder toggle when it is one.
struct TypeRow {
    label: String,
    text: Element,
    folder: Option<Element>,
}

fn type_rows(level: &str) -> Result<Vec<TypeRow>, ToolError> {
    let folders = shown(json!({ "name": TYPE_FOLDER, "under": level, "limit": 20 }))?;
    Ok(
        shown(json!({ "type": "SIText", "under": level, "limit": 30 }))?
            .into_iter()
            .filter_map(|text| {
                let label = plain(&text)?;
                let folder = folders
                    .iter()
                    .find(|f| text.path.starts_with(&format!("{}/", parent(&f.path))))
                    .cloned();
                Some(TypeRow {
                    label,
                    text,
                    folder,
                })
            })
            .collect(),
    )
}

/// In the open type menu `host`, find the type `leaf_q` (inside `folder_q` when named): its label
/// and text to press, or every option seen, folders not opened listed as "Folder / …".
fn find_type(
    host: &Element,
    folder_q: Option<&str>,
    leaf_q: &str,
) -> Result<Result<(String, Element), Vec<String>>, ToolError> {
    let nested = format!("{}/1", host.path);
    let mut options: Vec<String> = Vec::new();
    let mut last: Vec<String> = Vec::new();
    for row in type_rows(&format!("{}/0", host.path))? {
        let Some(toggle) = row.folder else {
            options.push(row.label.clone());
            if folder_q.is_none() && same_label(&row.label, leaf_q) {
                return Ok(Ok((row.label, row.text)));
            }
            continue;
        };
        if folder_q.is_some_and(|f| !same_label(&row.label, f)) {
            options.push(format!("{} / …", row.label));
            continue;
        }
        press(&toggle)?;
        let previous = last.clone();
        let subs = wait_for(TYPE_STEP, "the set piece type folder opening", || {
            let subs = type_rows(&nested)?;
            let labels: Vec<String> = subs.iter().map(|r| r.label.clone()).collect();
            Ok((!labels.is_empty() && labels != previous).then_some(subs))
        })?;
        last = subs.iter().map(|r| r.label.clone()).collect();
        for sub in subs {
            options.push(format!("{} / {}", row.label, sub.label));
            if same_label(&sub.label, leaf_q) {
                return Ok(Ok((sub.label, sub.text)));
            }
        }
    }
    Ok(Err(options))
}

/// Make the set piece type `dropdown` show `want`, reading what it shows with `shown_type`. The
/// menu holds types and folders of types; the takers popup has the same menu, but its takers do
/// not always follow it, so `set_piece_takers_manage` chooses on the screen.
fn choose_type_in(
    dropdown: &Element,
    want: &str,
    shown_type: impl Fn() -> Result<Option<String>, ToolError>,
) -> Result<String, ToolError> {
    let (folder_q, leaf_q) = split_type(want);
    if let Some(shown_now) = shown_type()?
        && same_label(&shown_now, leaf_q)
    {
        return Ok(shown_now);
    }
    // Pressing the dropdown toggles its menu, so a menu left open is used as it is.
    if open_type_menu()?.is_none() {
        press(dropdown)?;
    }
    let host = wait_for(TYPE_STEP, "the set piece type menu opening", open_type_menu)?;
    let found = find_type(&host, folder_q, leaf_q);
    // Close the menu on every way out but a pick, so the next call finds the popup as it was.
    let closed = matches!(found, Ok(Ok(_))) || {
        press(dropdown)?;
        read_until(READ_BACK_TRIES, || Ok(open_type_menu()?.is_none()), |c| *c)?.0
    };
    let (label, text) = match found {
        Ok(Ok(pick)) => pick,
        Err(error) => return Err(error),
        Ok(Err(options)) => {
            return Err(ToolError::invalid(
                format!("{TYPE_STEP}: {want:?} is not one of the types the menu shows"),
                "Pass set_piece_type as one of the listed options, either the whole \"Folder / Type\" or just the type.",
            )
            .with_details(json!({
                "step": TYPE_STEP,
                "options": options,
                "menu_left_open": !closed,
            })));
        }
    };
    press(&text)?;
    let (done, shown_now) = read_until(READ_BACK_TRIES, &shown_type, |s| {
        s.as_deref().is_some_and(|s| same_label(s, &label))
    })?;
    if !done {
        return Err(not_confirmed(
            TYPE_STEP,
            format!("the screen shows {shown_now:?} after choosing set piece type {label:?}"),
        ));
    }
    Ok(label)
}

const MENTALITY_WRAP: &str = "mentality-tweaked-state";
const MENTALITY_OPTION_LIST: &str = "MentalitiesEditCardOptionList";
const MENTALITY_STEP: &str = "mentality_set";

/// Read the active tactic's displayed mentality text from `mentality-tweaked-state` (`primary-text`).
fn read_mentality_label(wrap_path: &str) -> Result<Option<String>, ToolError> {
    let primary = shown(json!({
        "type": "SIText",
        "name": "primary-text",
        "under": wrap_path,
        "limit": 5
    }))?;
    if let Some(label) = primary
        .into_iter()
        .filter_map(|el| plain(&el))
        .find(|s| !s.is_empty())
    {
        return Ok(Some(label));
    }
    Ok(
        shown(json!({ "type": "SIText", "under": wrap_path, "limit": 8 }))?
            .into_iter()
            .filter_map(|el| plain(&el))
            .find(|s| !s.is_empty()),
    )
}

/// Set the active tactic's mentality through the live Tactics UI (`mentality-tweaked-state` ->
/// `MentalitiesEditCardOptionList`) and verify the read-back label (#142).
///
/// Writing `TacticReference.Mentality` via the bridge reads back the integer without updating the
/// active tactic slot's mentality in FM 27; pressing the mentality selector in `TacticalPlannerTool`
/// (or `FullScreenTeamSelection`) applies the change to the active tactic and persists it.
pub(crate) fn set_mentality_ui(want: &str) -> Result<Value, ToolError> {
    open_tactics()?;
    let wrap = wait_for(
        MENTALITY_STEP,
        "mentality-tweaked-state on tactics screen",
        || {
            Ok(shown(json!({ "name": MENTALITY_WRAP, "limit": 5 }))?
                .into_iter()
                .next())
        },
    )?;
    let before = read_mentality_label(&wrap.path)?;
    let button = shown(json!({ "type": "SIButton", "under": wrap.path, "limit": 5 }))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            not_confirmed(
                MENTALITY_STEP,
                "mentality button not found under mentality-tweaked-state",
            )
        })?;

    let read_options = || -> Result<Vec<(String, Element)>, ToolError> {
        if let Some(list) = shown(json!({ "name": MENTALITY_OPTION_LIST, "limit": 3 }))?
            .into_iter()
            .next()
        {
            let titles: Vec<(String, Element)> = shown(json!({
                "type": "SIText",
                "name": "title",
                "under": list.path,
                "limit": 20
            }))?
            .into_iter()
            .filter_map(|el| {
                let s = plain(&el)?;
                (!s.is_empty()).then_some((s, el))
            })
            .collect();
            if !titles.is_empty() {
                return Ok(titles);
            }
        }
        if let Some(menu) = find(json!({ "name": "FloatingElement", "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        {
            let opts: Vec<(String, Element)> = shown(json!({
                "type": "SIText",
                "under": menu.path,
                "limit": 20
            }))?
            .into_iter()
            .filter_map(|el| {
                let s = plain(&el)?;
                (!s.is_empty()).then_some((s, el))
            })
            .collect();
            if !opts.is_empty() {
                return Ok(opts);
            }
        }
        Ok(Vec::new())
    };

    let mut options = read_options()?;
    if options.is_empty() {
        press(&button)?;
        options = wait_for(
            MENTALITY_STEP,
            "MentalitiesEditCardOptionList opening",
            || {
                let opts = read_options()?;
                Ok((!opts.is_empty()).then_some(opts))
            },
        )?;
    }

    let labels: Vec<String> = options.iter().map(|(label, _)| label.clone()).collect();
    let Some(picked_idx) = crate::game::match_day::pick_mentality_index(&labels, want) else {
        let _ = press(&button);
        return Err(ToolError::invalid(
            format!("unknown mentality {want:?}"),
            format!("Pass one of very_defensive, defensive, cautious, balanced, positive, attacking, very_attacking, or one of: {}", labels.join(", ")),
        )
        .with_details(json!({ "options": labels })));
    };
    let (chosen_label, chosen_el) = options[picked_idx].clone();
    press(&chosen_el)?;

    let (done, after) = read_until(
        READ_BACK_TRIES,
        || read_mentality_label(&wrap.path),
        |shown_now| {
            shown_now
                .as_deref()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case(chosen_label.trim()))
        },
    )?;
    if !done {
        return Err(not_confirmed(
            MENTALITY_STEP,
            format!("mentality-tweaked-state shows {after:?} after selecting {chosen_label:?}"),
        )
        .with_details(json!({
            "before": before,
            "after": after,
            "requested": want,
            "chosen": chosen_label,
            "options": labels,
        })));
    }
    let changed = before
        .as_deref()
        .is_none_or(|b| !b.trim().eq_ignore_ascii_case(chosen_label.trim()));
    Ok(json!({
        "field": "mentality",
        "property": "Mentality",
        "value": want,
        "before": before,
        "after": after,
        "readback": chosen_label,
        "changed": changed,
        "verified": true,
        "options": labels,
        "note": null,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    fn element(kind: &str, path: &str, name: Option<&str>, extra: Value) -> Element {
        let mut value = json!({ "type": kind, "path": path, "name": name, "shown": true });
        for (key, field) in extra.as_object().into_iter().flatten() {
            value[key] = field.clone();
        }
        Element::parse(&value)
    }

    #[test]
    fn a_list_row_takes_its_name_cell_and_toggle_from_inside_it() {
        let rows = [
            element(
                "BindingRoot",
                "0/1/9",
                None,
                json!({ "classes": ["streamed-table__row"] }),
            ),
            element(
                "BindingRoot",
                "0/1/10",
                None,
                json!({ "classes": ["streamed-table__row"] }),
            ),
        ];
        let cells = [
            element("SelectionCell", "0/1/9/0/1/0/0", None, json!({})),
            element("SelectionCell", "0/1/10/0/1/0/0", None, json!({})),
        ];
        let toggles = [
            element(
                "ExpandedToggle",
                "0/1/9/0/1/0/0/0/0",
                None,
                json!({ "value": "false" }),
            ),
            element(
                "ExpandedToggle",
                "0/1/10/0/1/0/0/0/0",
                None,
                json!({ "value": "true" }),
            ),
        ];
        let names = [
            element(
                "SIText",
                "0/1/9/0/1/0/3/0",
                Some("primary-text"),
                json!({ "text": "<link=\"0\">Mason Mount</link>", "ancestors": ["player-name-button-template"] }),
            ),
            element(
                "SIText",
                "0/1/10/0/1/0/3/0",
                Some("primary-text"),
                json!({ "text": "Rui Araki", "enabled": false, "ancestors": ["player-name-button-template"] }),
            ),
        ];
        let read = rows_from(&rows, &cells, &toggles, &names);
        assert_eq!(
            read,
            [
                ListRow {
                    name: "Mason Mount".into(),
                    cell: "0/1/9/0/1/0/0".into(),
                    selected: false,
                    enabled: true
                },
                ListRow {
                    name: "Rui Araki".into(),
                    cell: "0/1/10/0/1/0/0".into(),
                    selected: true,
                    enabled: false
                },
            ]
        );
        assert_eq!(selected(&read), ["Rui Araki"]);
    }

    #[test]
    fn a_row_is_found_by_the_whole_name_and_a_shared_first_name_is_refused() {
        let row = |name: &str| ListRow {
            name: name.into(),
            ..ListRow::default()
        };
        let rows = [
            row("João Palhinha"),
            row("João Fonseca"),
            row("Mason Mount"),
        ];
        assert_eq!(row_for(&rows, "mason mount").unwrap().name, "Mason Mount");
        assert_eq!(row_for(&rows, "J. Palhinha").unwrap().name, "João Palhinha");
        assert!(row_for(&rows, "Mount").is_err());
        assert!(row_for(&rows, "Rui Araki").is_err());
        let twins = [row("João Palhinha"), row("J. Palhinha")];
        assert!(row_for(&twins, "João Palhinha").is_err());
    }

    #[test]
    fn a_set_piece_type_may_name_its_folder() {
        assert_eq!(split_type("Livres / Largo"), (Some("Livres"), "Largo"));
        assert_eq!(
            split_type("Free Kicks > Wide"),
            (Some("Free Kicks"), "Wide")
        );
        assert_eq!(split_type(" Cantos "), (None, "Cantos"));
        assert!(same_label("LARGO", " largo"));
        assert!(!same_label("Largo", "Longo"));
    }

    #[test]
    fn an_add_to_both_feet_holds_only_when_both_lists_name_the_player() {
        let takers = |names: &[&str]| -> Vec<(String, String, String)> {
            names
                .iter()
                .map(|name| (String::new(), name.to_string(), String::new()))
                .collect()
        };
        let (left, right) = (takers(&["Dodi Lukébakio"]), takers(&["Jakub Kamiński"]));
        assert!(Feet::Right.holds(&left, &right, "Jakub Kamiński"));
        assert!(!Feet::Left.holds(&left, &right, "Jakub Kamiński"));
        assert!(!Feet::Both.holds(&left, &right, "Jakub Kamiński"));
        let both = takers(&["Dodi Lukébakio", "Jakub Kamiński"]);
        assert!(Feet::Both.holds(&both, &right, "Jakub Kamiński"));
        assert_eq!(Feet::parse(Some("Both")).unwrap(), Feet::Both);
        assert!(Feet::parse(None).is_err());
        assert!(Feet::parse(Some("middle")).is_err());
    }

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

    #[test]
    fn team_selection_subtab_picks_by_slot_in_any_language_with_label_fallback() {
        let buttons: Vec<Element> = (0..4)
            .map(|i| element("SIButton", &format!("0/tabs/{i}"), None, json!({})))
            .collect();
        assert_eq!(
            pick_team_selection_tab(&buttons, &[], SET_PIECES_TAB_INDEX, &SET_PIECES_KEY)
                .unwrap()
                .path,
            "0/tabs/1"
        );
        assert_eq!(
            pick_team_selection_tab(&buttons, &[], PENALTIES_TAB_INDEX, &PENALTIES_KEY)
                .unwrap()
                .path,
            "0/tabs/2"
        );
        assert_eq!(
            pick_team_selection_tab(&buttons, &[], OPPOSITION_TAB_INDEX, &OPPOSITION_KEY)
                .unwrap()
                .path,
            "0/tabs/3"
        );

        // 5-button bar (6-tab layout with Opposition as dropdown): slots 1 and 2 are still Set
        // Pieces and Penalties, while Opposition Instructions is resolved via dropdown menu slot 0.
        let five_buttons: Vec<Element> = (0..5)
            .map(|i| element("SIButton", &format!("0/tabs5/{i}"), None, json!({})))
            .collect();
        assert_eq!(
            pick_team_selection_tab(&five_buttons, &[], SET_PIECES_TAB_INDEX, &SET_PIECES_KEY)
                .unwrap()
                .path,
            "0/tabs5/1"
        );
        assert_eq!(
            pick_team_selection_tab(&five_buttons, &[], PENALTIES_TAB_INDEX, &PENALTIES_KEY)
                .unwrap()
                .path,
            "0/tabs5/2"
        );
        assert!(
            pick_team_selection_tab(&five_buttons, &[], OPPOSITION_TAB_INDEX, &OPPOSITION_KEY)
                .is_none()
        );
        let menu_entries: Vec<Element> = ["Adversaire", "Rapport", "Priorités"]
            .into_iter()
            .enumerate()
            .map(|(i, t)| {
                element(
                    "SIText",
                    &format!("0/menu/{i}"),
                    Some("NavEntry"),
                    json!({"text": t}),
                )
            })
            .collect();
        assert_eq!(
            pick_opposition_instructions_entry(&menu_entries)
                .unwrap()
                .path,
            "0/menu/0"
        );

        let short_buttons = vec![element("SIButton", "0/tabs/0", None, json!({}))];
        let texts = vec![element(
            "SIText",
            "0/tabs/0/txt",
            None,
            json!({ "text": "Bolas Paradas" }),
        )];
        assert_eq!(
            pick_team_selection_tab(
                &short_buttons,
                &texts,
                SET_PIECES_TAB_INDEX,
                &SET_PIECES_KEY
            )
            .unwrap()
            .path,
            "0/tabs/0/txt"
        );
    }

    /// The penalty takers on `OnThePitchPenaltiesTool`: each row a rank, a name and its up, down
    /// and remove buttons. After a press the list rebinds: the next `partial_reads` reads show
    /// only the last row, as live (#185), before the whole list draws in its new order.
    mod penalties {
        use std::sync::{Arc, Mutex};

        use serde_json::{Value, json};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake;
        use crate::reply::Code;

        struct Takers {
            names: Vec<String>,
            rebinding: usize,
            partial_reads: usize,
            /// A press the game reorders wrongly: the list settles on this order instead.
            settles_on: Option<Vec<String>>,
            /// The player list (`LHSPanel`) beside the takers, and the row selected in it.
            squad: Vec<String>,
            selected: Option<usize>,
            presses: usize,
        }

        /// The player list: a row per squad player, its selection cell and toggle, and the
        /// penalty list's add button.
        fn squad_elements(state: &Takers) -> Vec<Value> {
            let mut out = vec![fake::element(
                "0/pt/lhs",
                Some("LHSPanel"),
                "VisualElement",
                None,
                &[],
            )];
            for (i, name) in state.squad.iter().enumerate() {
                let row = format!("0/pt/lhs/l{i}");
                let mut root = fake::element(&row, None, "BindingRoot", None, &[]);
                root["classes"] = json!(["streamed-table__row"]);
                out.push(root);
                out.push(fake::element(
                    &format!("{row}/c"),
                    None,
                    "SelectionCell",
                    None,
                    &[],
                ));
                let mut toggle = fake::element(&format!("{row}/c/tg"), None, "Toggle", None, &[]);
                toggle["value"] = json!((state.selected == Some(i)).to_string());
                out.push(toggle);
                out.push(fake::element(
                    &format!("{row}/n/t"),
                    Some("primary-text"),
                    "SIText",
                    Some(name),
                    &["player-name-button-template"],
                ));
            }
            out.push(fake::element(
                "0/pt/lhs/b/add",
                None,
                "SIButton",
                None,
                &["Buttons"],
            ));
            out
        }

        fn elements(state: &mut Takers, counting: bool) -> Vec<Value> {
            let mut out = vec![
                fake::element(
                    "0/pt",
                    Some("OnThePitchPenaltiesTool"),
                    "VisualElement",
                    None,
                    &[],
                ),
                fake::element("0/pt/rhs", Some("RHSPanel"), "VisualElement", None, &[]),
            ];
            out.extend(squad_elements(state));
            let n = state.names.len();
            let first = if state.rebinding > 0 {
                if counting {
                    state.rebinding -= 1;
                }
                n.saturating_sub(1)
            } else {
                0
            };
            for i in first..n {
                let row = format!("0/pt/rhs/r{i}");
                let rank = (i + 1).to_string();
                out.push(fake::element(
                    &format!("{row}/rank"),
                    None,
                    "SIText",
                    Some(&rank),
                    &[],
                ));
                out.push(fake::element(
                    &format!("{row}/n/t"),
                    Some("primary-text"),
                    "SIText",
                    Some(&state.names[i]),
                    &["player-name-button-template"],
                ));
                if i > 0 {
                    out.push(fake::element(
                        &format!("{row}/up"),
                        None,
                        "SIButton",
                        None,
                        &["upenabled"],
                    ));
                }
                if i + 1 < n {
                    out.push(fake::element(
                        &format!("{row}/down"),
                        None,
                        "SIButton",
                        None,
                        &["downenabled"],
                    ));
                }
                out.push(fake::element(
                    &format!("{row}/rm"),
                    None,
                    "SIButton",
                    None,
                    &[],
                ));
            }
            out
        }

        fn server(partial_reads: usize, settles_on: Option<Vec<String>>) -> ScriptedServer {
            server_counting(partial_reads, settles_on).0
        }

        fn server_counting(
            partial_reads: usize,
            settles_on: Option<Vec<String>>,
        ) -> (ScriptedServer, Arc<Mutex<Takers>>) {
            let state = Arc::new(Mutex::new(Takers {
                names: ["Viktor Gyökeres", "Bukayo Saka", "Martin Ødegaard"]
                    .map(String::from)
                    .to_vec(),
                rebinding: 0,
                partial_reads,
                settles_on,
                squad: vec!["Kai Havertz".to_string()],
                selected: None,
                presses: 0,
            }));
            let shared = state.clone();
            let server = ScriptedServer::start(move |line| {
                let request: Value = serde_json::from_str(line).unwrap();
                let mut state = shared.lock().unwrap();
                let result = match request["op"].as_str().unwrap() {
                    "game_state" => json!({"open_panels": ["OnThePitchPenaltiesTool"]}),
                    "ui_find" => {
                        // One read of the takers is the SIText query under the panel.
                        let counting =
                            request["type"] == "SIText" && request["under"] == "0/pt/rhs";
                        fake::find(&elements(&mut state, counting), &request)
                    }
                    "ui_press" => {
                        let path = request["path"].as_str().unwrap();
                        state.presses += 1;
                        if path == "0/pt/lhs/b/add" {
                            let pick = state.selected.expect("add with nothing selected");
                            let added = state.squad[pick].clone();
                            state.names.push(added);
                            state.rebinding = state.partial_reads;
                            let id = id_of(line);
                            return json!({"id": id, "ok": true, "result": {"pressed": true}})
                                .to_string();
                        }
                        if let Some(row) = path
                            .strip_prefix("0/pt/lhs/l")
                            .and_then(|rest| rest.strip_suffix("/c"))
                        {
                            state.selected = Some(row.parse().unwrap());
                            let id = id_of(line);
                            return json!({"id": id, "ok": true, "result": {"pressed": true}})
                                .to_string();
                        }
                        let (row, button) = path
                            .strip_prefix("0/pt/rhs/r")
                            .and_then(|rest| rest.split_once('/'))
                            .unwrap();
                        let i: usize = row.parse().unwrap();
                        match button {
                            "up" => state.names.swap(i - 1, i),
                            "down" => state.names.swap(i, i + 1),
                            _ => {
                                state.names.remove(i);
                            }
                        }
                        if let Some(order) = state.settles_on.take() {
                            state.names = order;
                        }
                        state.rebinding = state.partial_reads;
                        json!({"pressed": true})
                    }
                    op => panic!("unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": result}).to_string()
            });
            (server, state)
        }

        fn names(takers: &Value) -> Vec<&str> {
            takers
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["player"].as_str().unwrap())
                .collect()
        }

        #[test]
        fn a_move_waits_for_the_whole_list_not_a_read_mid_rebind() {
            // Live (2026-12-09, #185): the reply listed only "Martin Ødegaard" rank 3.
            let server = server(2, None);
            let _env = BridgeEnv::set(server.addr());
            let reply = super::super::penalties_manage(
                &json!({"player": "Bukayo Saka", "action": "move_up", "apply": true}),
            )
            .unwrap();
            assert_eq!(
                names(&reply["takers"]),
                ["Bukayo Saka", "Viktor Gyökeres", "Martin Ødegaard"]
            );
            assert_eq!(reply["takers"][0]["rank"], "1");
            assert_eq!(reply["changed"], json!(true));
            crate::tools::assert_reply_declared("game_penalties_manage", &reply);
        }

        #[test]
        fn a_remove_waits_for_the_list_one_shorter() {
            let server = server(2, None);
            let _env = BridgeEnv::set(server.addr());
            let reply = super::super::penalties_manage(
                &json!({"player": "Viktor Gyökeres", "action": "remove", "apply": true}),
            )
            .unwrap();
            assert_eq!(names(&reply["takers"]), ["Bukayo Saka", "Martin Ødegaard"]);
        }

        #[test]
        fn a_list_that_never_settles_on_the_expected_order_is_not_confirmed() {
            let wrong = ["Martin Ødegaard", "Viktor Gyökeres", "Bukayo Saka"]
                .map(String::from)
                .to_vec();
            let server = server(0, Some(wrong));
            let _env = BridgeEnv::set(server.addr());
            let error = super::super::penalties_manage(
                &json!({"player": "Bukayo Saka", "action": "move_up", "apply": true}),
            )
            .unwrap_err();
            assert_eq!(error.code, Code::NotConfirmed);
            let details = error.details.as_deref().unwrap();
            assert_eq!(names(&details["takers"]).len(), 3);
        }

        #[test]
        fn a_move_still_rebinding_when_the_read_back_ends_is_not_confirmed_not_before() {
            // The rebind outlasts every read-back: neither the partial list nor `before` is
            // given as the takers.
            let server = server(100, None);
            let _env = BridgeEnv::set(server.addr());
            let error = super::super::penalties_manage(
                &json!({"player": "Bukayo Saka", "action": "move_up", "apply": true}),
            )
            .unwrap_err();
            assert_eq!(error.code, Code::NotConfirmed);
            let details = error.details.as_deref().unwrap();
            assert_eq!(names(&details["takers"]), ["Martin Ødegaard"]);
            assert_eq!(
                details["expected"],
                json!(["Bukayo Saka", "Viktor Gyökeres", "Martin Ødegaard"])
            );
        }

        #[test]
        fn an_add_waits_for_every_earlier_taker_and_the_new_one() {
            let server = server(2, None);
            let _env = BridgeEnv::set(server.addr());
            let reply = super::super::penalties_manage(
                &json!({"player": "Kai Havertz", "action": "add", "confirm": true}),
            )
            .unwrap();
            assert_eq!(
                names(&reply["takers"]),
                [
                    "Viktor Gyökeres",
                    "Bukayo Saka",
                    "Martin Ødegaard",
                    "Kai Havertz"
                ]
            );
            assert_eq!(names(&reply["before"]).len(), 3);
            crate::tools::assert_reply_declared("game_penalties_manage", &reply);
        }

        #[test]
        fn an_add_whose_list_never_comes_back_whole_is_not_confirmed() {
            // Live (#185): mid-rebind the list shows the last row only, the added player. That
            // partial list is not the takers.
            let server = server(100, None);
            let _env = BridgeEnv::set(server.addr());
            let error = super::super::penalties_manage(
                &json!({"player": "Kai Havertz", "action": "add", "confirm": true}),
            )
            .unwrap_err();
            assert_eq!(error.code, Code::NotConfirmed);
            let details = error.details.as_deref().unwrap();
            assert_eq!(details["player_listed"], json!(true));
            assert_eq!(names(&details["takers"]), ["Kai Havertz"]);
            assert_eq!(names(&details["before"]).len(), 3);
        }

        #[test]
        fn an_add_of_a_listed_taker_is_refused_without_a_press() {
            let (server, state) = server_counting(0, None);
            let _env = BridgeEnv::set(server.addr());
            let error = super::super::penalties_manage(
                &json!({"player": "Bukayo Saka", "action": "add", "confirm": true}),
            )
            .unwrap_err();
            assert_eq!(error.code, Code::PreconditionFailed);
            assert_eq!(state.lock().unwrap().presses, 0);
        }
    }

    #[test]
    fn the_expected_takers_follow_the_action() {
        let names: Vec<String> = ["A", "B", "C"].map(String::from).to_vec();
        assert_eq!(
            expected_takers(&names, 1, "move_up").unwrap(),
            ["B", "A", "C"]
        );
        assert_eq!(expected_takers(&names, 1, "down").unwrap(), ["A", "C", "B"]);
        assert_eq!(expected_takers(&names, 0, "remove").unwrap(), ["B", "C"]);
        assert!(expected_takers(&names, 0, "move_up").is_none());
        assert!(expected_takers(&names, 2, "move_down").is_none());
        let rows = |n: &[&str]| -> Vec<(String, String, String)> {
            n.iter()
                .map(|p| (String::new(), p.to_string(), String::new()))
                .collect()
        };
        assert!(!shows_takers(
            &rows(&["C"]),
            &["B".into(), "A".into(), "C".into()]
        ));
        assert!(add_settled(
            &rows(&["A", "B", "D"]),
            &rows(&["A", "B"]),
            "D"
        ));
        assert!(!add_settled(&rows(&["D"]), &rows(&["A", "B"]), "D"));
    }

    #[test]
    fn match_aim_option_prefers_exact_then_alias_then_substring() {
        let pt: Vec<String> = [
            "Misto",
            "Curto",
            "1º Poste",
            "2º Poste",
            "Ficar no Limite da Área",
            "Centro",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(match_aim_option(&pt, "Misto"), Some(0));
        assert_eq!(match_aim_option(&pt, "short"), Some(1));
        assert_eq!(match_aim_option(&pt, "near post"), Some(2));
        assert_eq!(match_aim_option(&pt, "far post"), Some(3));
        assert_eq!(match_aim_option(&pt, "limite da área"), Some(4));
        assert_eq!(match_aim_option(&pt, "centre"), Some(5));
        assert_eq!(match_aim_option(&pt, "center"), Some(5));
        assert_eq!(match_aim_option(&pt, "unknown"), None);
    }

    #[test]
    fn classify_missing_taker_button_separates_late_button_from_genuine_refusal() {
        let atk_corners = json!({
            "set_piece_type": "Corners",
            "scenario": "Attacking",
            "taker": null
        });
        let atk_binding = json!({
            "SetPieceType": 5,
            "SetPieceScenario": 1,
            "SetPieceTaker": "FM.UI.PersonReference"
        });
        // Attacking corner with bound taker + category headers -> late/undrawn screen (BackendError).
        let late = classify_missing_taker_button(&atk_corners, Some(&atk_binding), true);
        assert_eq!(late.code, Code::NotConfirmed);

        // Throw-in (attacking scenario, bound taker, NO category headers) -> genuine refusal.
        let throw_in = json!({
            "set_piece_type": "Middle Third",
            "scenario": "Attacking",
            "taker": null
        });
        let throw_err = classify_missing_taker_button(&throw_in, Some(&atk_binding), false);
        assert_eq!(throw_err.code, Code::PreconditionFailed);

        // Defending corner (scenario == 2, NullReference taker) -> genuine refusal.
        let def_corners = json!({
            "set_piece_type": "Corners",
            "scenario": "Defending",
            "taker": null
        });
        let def_binding = json!({
            "SetPieceType": 0,
            "SetPieceScenario": 2,
            "SetPieceTaker": "SI.Bindable.NullReference"
        });
        let def_err = classify_missing_taker_button(&def_corners, Some(&def_binding), true);
        assert_eq!(def_err.code, Code::PreconditionFailed);
    }
}
