//! Live club screens composed in Rust on the UI bridge primitives (ADR 0011): club vision and
//! board objectives (`ClubVisionCard`).

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::labels::{contains_label, is_label, localized};
use crate::game::secondary_tabs::open_by_event;
use crate::game::ui::{
    Element, LIST_STEP, LIST_VIEWS, MENU_TRIES, MODAL_TRIES, READ_BACK_TRIES, find, matches_any,
    more_tab, nav_entry, not_confirmed, panel_closes, panel_open, panel_opens, pause, plain,
    poll_for, press, read_until, scan_list, shared_segments, shown, wait_for, wait_for_panel,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const CLUB_SCREEN: &str = "ClubScreen";
const CLUB_VISION_CARD: &str = "ClubVisionCard";
const BUDGET_DIALOG: &str = "ClubBudgetAdjustmentDialog";
const ACTIONS_PANEL: &str = "HumanActionsControlPanelBlock";
const SQUAD_SCREEN: &str = "SquadScreen";
const SQUAD_ATMOSPHERE_CARD: &str = "SquadAtmosphereCard";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const MENU: &str = "FloatingElement";
const VISION_LABELS: [&str; 2] = ["visão do clube", "club vision"];
const DYNAMICS_LABELS: [&str; 2] = ["dinâmica", "dynamics"];
const OVERVIEW_LABELS: [&str; 2] = ["visão geral", "overview"];
/// The USS class on the budget tile's `action-icon`. The tile's name is built from game data and
/// has no label id ("Transfer/Wage Budget" in English), so the icon tells the tiles apart.
const BUDGET_TILE_ICON: &str = "game-concepts-transfer_large";
/// The USS class on the responsibilities tile's `action-icon` (the game's own spelling).
const RESP_TILE_ICON: &str = "game-concepts-responsibilites_large";
const MAKE_BOARD_REQUEST_BUTTON: &str = "MakeBoardRequestButton";
const CHILD_DROPDOWN: &str = "ChildDropdown";
pub(crate) const MODAL_DIALOG: &str = "GenericModalDialog";

fn is_vision_label(label: &str) -> bool {
    is_label(label, &VISION_LABELS)
}

/// Ensure `ClubVisionCard` is open, navigating via `ClubScreen` -> "Visão do Clube" ->
/// "Visão do Clube" (`NavEntry`) when needed.
fn open_club_vision() -> Result<String, ToolError> {
    if !panel_open(CLUB_VISION_CARD)? && !open_by_event(CLUB_SCREEN, CLUB_VISION_CARD)? {
        if !panel_open(CLUB_SCREEN)? {
            bridge::open_tab(Some(CLUB_SCREEN))?;
            wait_for_panel(CLUB_VISION_CARD, CLUB_SCREEN)?;
            pause();
        }
        let tab = wait_for(CLUB_VISION_CARD, "the Club Vision tab showing", || {
            Ok(shown(json!({"type": "SIText", "limit": 80}))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS) && plain(el).as_deref().is_some_and(is_vision_label)
                }))
        })?;
        press(&tab)?;
        let entry = wait_for(CLUB_VISION_CARD, "the Club Vision menu opening", || {
            let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next() else {
                return Ok(None);
            };
            Ok(
                shown(json!({"type": "SIText", "under": menu.path, "limit": 30}))?
                    .into_iter()
                    .find(|el| {
                        el.name.as_deref() == Some("NavEntry")
                            && plain(el).as_deref().is_some_and(is_vision_label)
                    }),
            )
        })?;
        press(&entry)?;
        wait_for_panel(CLUB_VISION_CARD, CLUB_VISION_CARD)?;
        pause();
    }
    find(json!({"name": CLUB_VISION_CARD, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                CLUB_VISION_CARD,
                "ClubVisionCard is open but no element carries its name",
            )
        })
}

/// Parse the text elements of `ClubVisionCard` into board rating, culture, objectives and
/// highlights.
pub(crate) fn parse_club_vision(texts: &[(Option<String>, String)]) -> Value {
    let mut board_grade: Option<String> = None;
    let mut grades_text: Vec<String> = Vec::new();
    let mut culture: Vec<String> = Vec::new();
    let mut objectives: Vec<Value> = Vec::new();
    let mut highlights: Vec<String> = Vec::new();

    let mut in_highlights = false;
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        if contains_label(text, &["maiores destaques", "highlights"]) {
            in_highlights = true;
            i += 1;
            continue;
        }
        if in_highlights
            && contains_label(
                text,
                &["plano para 5 anos", "five year plan", "fazer pedido"],
            )
        {
            in_highlights = false;
        }

        match name.as_deref() {
            Some("grade-value") => {
                if board_grade.is_none() {
                    board_grade = Some(text.clone());
                }
            }
            Some("grade-text") => grades_text.push(text.clone()),
            Some("ClubVisionName") => {
                // Objectives are immediately followed by ImportanceText and ObjectiveProgressText.
                let next_imp = texts
                    .get(i + 1)
                    .filter(|(n, _)| n.as_deref() == Some("ImportanceText"))
                    .map(|(_, t)| t.clone());
                let next_prog = texts
                    .get(i + 2)
                    .filter(|(n, _)| n.as_deref() == Some("ObjectiveProgressText"))
                    .map(|(_, t)| t.clone());
                if next_imp.is_some() || next_prog.is_some() {
                    objectives.push(json!({
                        "objective": text,
                        "importance": next_imp,
                        "progress": next_prog,
                    }));
                    i += 1 + usize::from(next_imp.is_some()) + usize::from(next_prog.is_some());
                    continue;
                }
                culture.push(text.clone());
            }
            None if in_highlights => {
                highlights.push(text.clone());
            }
            _ => {}
        }
        i += 1;
    }

    json!({
        "board_grade": board_grade,
        "board_mood": grades_text.first().cloned(),
        "supporters_mood": grades_text.get(1).cloned(),
        "culture": culture,
        "objectives": objectives,
        "highlights": highlights,
    })
}

/// The `game_club_vision_read` tool: open `ClubVisionCard` and read the board's rating, club
/// culture, current objectives (with importance and progress) and board highlights/criticisms.
pub fn club_vision_read(_arguments: &Value) -> ToolResult {
    let card = open_club_vision()?;
    let raw = shown(json!({"type": "SIText", "under": card, "limit": 120}))?;
    let texts: Vec<(Option<String>, String)> = raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect();
    Ok(parse_club_vision(&texts))
}

/// Ensure `SquadAtmosphereCard` is open via `SquadScreen` -> "Dinâmica" -> "Visão Geral".
fn open_squad_dynamics() -> Result<String, ToolError> {
    if !panel_open(SQUAD_ATMOSPHERE_CARD)? && !open_by_event(SQUAD_SCREEN, SQUAD_ATMOSPHERE_CARD)? {
        if !panel_open(SQUAD_SCREEN)? {
            bridge::open_tab(Some(SQUAD_SCREEN))?;
            wait_for_panel(SQUAD_ATMOSPHERE_CARD, SQUAD_SCREEN)?;
            pause();
        }
        let tab = wait_for(SQUAD_ATMOSPHERE_CARD, "the Dynamics tab showing", || {
            Ok(shown(json!({"type": "SIText", "limit": 80}))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|l| matches_any(l, &DYNAMICS_LABELS))
                }))
        })?;
        press(&tab)?;
        let entry = wait_for(SQUAD_ATMOSPHERE_CARD, "the Dynamics menu opening", || {
            let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next() else {
                return Ok(None);
            };
            Ok(
                shown(json!({"type": "SIText", "under": menu.path, "limit": 30}))?
                    .into_iter()
                    .find(|el| {
                        el.name.as_deref() == Some("NavEntry")
                            && plain(el)
                                .as_deref()
                                .is_some_and(|l| matches_any(l, &OVERVIEW_LABELS))
                    }),
            )
        })?;
        press(&entry)?;
        wait_for_panel(SQUAD_ATMOSPHERE_CARD, SQUAD_ATMOSPHERE_CARD)?;
        pause();
    }
    find(json!({"name": SQUAD_ATMOSPHERE_CARD, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                SQUAD_ATMOSPHERE_CARD,
                "SquadAtmosphereCard is open but no element carries its name",
            )
        })
}

/// Parse the text elements of `SquadAtmosphereCard` into squad issues, unhappy summary, social
/// groups and player happiness entries.
pub(crate) fn parse_squad_dynamics(texts: &[(Option<String>, String)]) -> Value {
    let mut issues: Vec<Value> = Vec::new();
    let mut social_groups: Vec<Value> = Vec::new();
    let mut players: Vec<Value> = Vec::new();
    let mut unhappy_summary: Option<String> = None;
    let mut squad_size: Option<String> = None;

    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];

        // Issue row pattern: (None, severity), (Some("primary-text"), player), (None, reason),
        // (None, support), (None, oppose), (None, promise).
        if name.is_none()
            && texts
                .get(i + 1)
                .is_some_and(|(n, _)| n.as_deref() == Some("primary-text"))
            && texts.get(i + 2).is_some_and(|(n, _)| n.is_none())
            && texts.get(i + 5).is_some()
        {
            issues.push(json!({
                "severity": text,
                "player": texts[i + 1].1,
                "reason": texts[i + 2].1,
                "support": texts[i + 3].1,
                "oppose": texts[i + 4].1,
                "promise": texts[i + 5].1,
            }));
            i += 6;
            continue;
        }

        // "0 jogadores descontentes" / "2 unhappy players": a count, unlike a player's happiness
        // ("Descontente"), which the table's singular would also match.
        if text.chars().any(|c| c.is_ascii_digit())
            && contains_label(text, &["descontentes", "unhappy"])
        {
            unhappy_summary = Some(text.clone());
            i += 1;
            continue;
        }
        // "Jogadores da equipa 23" in Portuguese, "23 squad players" in English: the number moves,
        // so the text is matched anywhere. The sibling "Senior Squad Players (23)" heading has no
        // element name; this one is named `text`.
        if name.as_deref() == Some("text")
            && contains_label(text, &["jogadores da equipa", "squad players"])
        {
            squad_size = Some(text.clone());
            i += 1;
            continue;
        }
        // Social group pair: ("text", group_name) followed by ("text", numeric count).
        if name.as_deref() == Some("text")
            && text.parse::<u32>().is_err()
            && let Some((Some(next_name), next_text)) = texts.get(i + 1)
            && next_name == "text"
            && let Ok(count) = next_text.parse::<u32>()
        {
            social_groups.push(json!({
                "group": text,
                "count": count,
            }));
            i += 2;
            continue;
        }
        // Player happiness pair: ("primary-text", player_name) followed by ("text", mood).
        if name.as_deref() == Some("primary-text") {
            let mood = texts
                .get(i + 1)
                .filter(|(n, _)| n.as_deref() == Some("text"))
                .map(|(_, t)| t.clone());
            players.push(json!({
                "player": text,
                "happiness": mood,
            }));
            i += 1 + usize::from(mood.is_some());
            continue;
        }
        i += 1;
    }

    json!({
        "unhappy_summary": unhappy_summary,
        "squad_size": squad_size,
        "issues_count": issues.len(),
        "issues": issues,
        "social_groups": social_groups,
        "players": players,
    })
}

/// The `game_squad_dynamics_read` tool: open `SquadAtmosphereCard` (`SquadScreen` -> Dinâmica ->
/// Visão Geral) and read player issues, unhappy summary, social groups and squad happiness.
pub fn squad_dynamics_read(_arguments: &Value) -> ToolResult {
    let card = open_squad_dynamics()?;
    let raw = shown(json!({"type": "SIText", "under": card, "limit": 120}))?;
    let texts: Vec<(Option<String>, String)> = raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect();
    Ok(parse_squad_dynamics(&texts))
}

const TRAINING_SCREEN: &str = "TrainingScreen";
/// Every top-level screen whose `HumanActionsControlPanelBlock` carries a Responsibilities tile
/// (`game-concepts-responsibilites_large`), in reading order. In FM 27 responsibilities are split
/// by area rather than collected in one popup (#73): `ClubScreen` holds staff hiring/selection,
/// `RecruitmentScreen` holds transfers/sales/contracts for every squad (first team, B, U23, U19),
/// `SquadScreen` holds match-day and friendlies, and `TrainingScreen` holds training.
const RESP_SCREENS: [(&str, &str); 4] = [
    ("staff", CLUB_SCREEN),
    ("recruitment", RECRUITMENT_SCREEN),
    ("squad", SQUAD_SCREEN),
    ("training", TRAINING_SCREEN),
];
const RESP_SCROLL_STEP: f64 = 450.0;

/// Press one of the action tiles on `screen`'s `HumanActionsControlPanelBlock`: the tile whose
/// `action-icon` carries the USS class `icon`. Each tile's `item-binding-setter` holds both its
/// icon and its `action-button`.
fn press_action_tile(screen: &str, step: &str, icon: &str) -> Result<(), ToolError> {
    if !panel_open(screen)? {
        bridge::open_tab(Some(screen))?;
        wait_for_panel(step, screen)?;
        pause();
    }
    let screen_root = wait_for(step, &format!("{screen} showing"), || {
        Ok(find(json!({"name": screen, "limit": 3}))?
            .into_iter()
            .find(|el| el.shown))
    })?;
    let panel = wait_for(step, "HumanActionsControlPanelBlock showing", || {
        Ok(
            find(json!({"name": ACTIONS_PANEL, "under": screen_root.path, "limit": 3}))?
                .into_iter()
                .find(|el| el.shown),
        )
    })?;
    let icons = shown(json!({"name": "action-icon", "under": panel.path, "limit": 20}))?;
    let tiles = find(json!({"name": "item-binding-setter", "under": panel.path, "limit": 20}))?;
    let tile = tile_with_icon(&icons, &tiles, icon)
        .ok_or_else(|| not_confirmed(step, format!("no {screen} action tile shows {icon}")))?;
    let btn = find(json!({
        "name": "action-button",
        "type": "SIButton",
        "under": tile.path,
        "limit": 2
    }))?
    .into_iter()
    .next()
    .ok_or_else(|| not_confirmed(step, format!("the {screen} tile has no action-button")))?;
    press(&btn)?;
    pause();
    Ok(())
}

fn press_club_action_tile(step: &str, icon: &str) -> Result<(), ToolError> {
    press_action_tile(CLUB_SCREEN, step, icon)
}

/// The tile among `tiles` that holds the `action-icon` carrying `class`.
fn tile_with_icon<'a>(icons: &[Element], tiles: &'a [Element], class: &str) -> Option<&'a Element> {
    let icon = icons
        .iter()
        .find(|icon| icon.classes.iter().any(|c| c == class))?;
    tiles.iter().find(|tile| tile.contains(icon))
}

fn read_budget_dialog(dlg: &str) -> Result<Value, ToolError> {
    let texts: Vec<(Option<String>, String)> =
        shown(json!({"type": "SIText", "under": dlg, "limit": 30}))?
            .into_iter()
            .filter_map(|el| {
                let text = plain(&el)?;
                Some((el.name, text))
            })
            .collect();
    let mut wage_budget = None;
    let mut transfer_budget = None;
    let mut current_spend = None;
    for (i, (name, text)) in texts.iter().enumerate() {
        if is_label(text, &["salários", "wage budget"])
            && let Some((_, next)) = texts.get(i + 1)
        {
            wage_budget = Some(next.clone());
        } else if is_label(text, &["transferências", "transfer budget"])
            && let Some((_, next)) = texts.get(i + 1)
        {
            transfer_budget = Some(next.clone());
        } else if name.as_deref() == Some("CurrentSpendText") {
            current_spend = Some(text.clone());
        }
    }
    Ok(json!({
        "wage_budget": wage_budget,
        "transfer_budget": transfer_budget,
        "current_spend": current_spend,
    }))
}

fn close_budget_dialog(dlg: &str, confirm: bool) -> Result<String, ToolError> {
    // "Got It" in English has no label id of its own; the dialog names its two buttons.
    let button = if confirm {
        "ConfirmButton"
    } else {
        "CancelButton"
    };
    let btn = shown(json!({"name": "label", "under": dlg, "limit": 10}))?
        .into_iter()
        .find(|el| el.under(button))
        .ok_or_else(|| {
            not_confirmed(
                BUDGET_DIALOG,
                format!("ClubBudgetAdjustmentDialog shows no {button}"),
            )
        })?;
    if !btn.enabled {
        return Err(not_confirmed(
            BUDGET_DIALOG,
            format!("ClubBudgetAdjustmentDialog's {button} is disabled"),
        ));
    }
    let label = plain(&btn).unwrap_or_default();
    press(&btn)?;
    pause();
    Ok(label)
}

/// The `game_budget_adjust` tool: open `ClubBudgetAdjustmentDialog` from `ClubScreen`, read
/// transfer and wage budgets, optionally move the `SISlider` to `ratio` (0.0 = max transfer,
/// 1.0 = max wage, or whatever the game's slider range maps to), and either confirm (`confirm:
/// true`) or cancel (`confirm: false`, default).
pub fn budget_adjust(arguments: &Value) -> ToolResult {
    let ratio = arguments.get("ratio").and_then(Value::as_f64);
    if let Some(r) = ratio
        && !(0.0..=1.0).contains(&r)
    {
        return Err(ToolError::invalid(
            format!("ratio {r} must be between 0.0 and 1.0"),
            "Pass ratio as a fraction between 0.0 and 1.0.",
        ));
    }
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if !panel_open(BUDGET_DIALOG)? {
        press_club_action_tile(BUDGET_DIALOG, BUDGET_TILE_ICON)?;
        wait_for_panel(BUDGET_DIALOG, BUDGET_DIALOG)?;
        pause();
    }
    let dlg = find(json!({"name": BUDGET_DIALOG, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(BUDGET_DIALOG, "ClubBudgetAdjustmentDialog has no root"))?;

    let before = read_budget_dialog(&dlg)?;
    let slider_reply = if let Some(r) = ratio {
        let slider = find(json!({"type": "SISlider", "under": dlg, "limit": 3}))?
            .into_iter()
            .next()
            .ok_or_else(|| not_confirmed(BUDGET_DIALOG, "no SISlider on budget dialog"))?;
        // Probe current range, then set value = min + r * (max - min).
        let probe = bridge::ui_set_value(&slider.path, json!(0.0))?;
        let min = probe["min"].as_f64().unwrap_or(0.0);
        let max = probe["max"].as_f64().unwrap_or(100.0);
        let target = min + r * (max - min);
        let set = bridge::ui_set_value(&slider.path, json!(target))?;
        pause();
        Some(set)
    } else {
        None
    };

    let after = read_budget_dialog(&dlg)?;
    let closed_with = close_budget_dialog(&dlg, confirm)?;

    Ok(json!({
        "confirmed": confirm,
        "closed_with": closed_with,
        "before": before,
        "after": after,
        "slider": slider_reply,
    }))
}

fn has_resp_rows(menu: &str) -> Result<bool, ToolError> {
    Ok(!shown(json!({"name": "RespNameText", "under": menu, "limit": 3}))?.is_empty())
}

/// Open the Responsibilities popup attached to `screen` (`ClubScreen`, `RecruitmentScreen`,
/// `SquadScreen`, or `TrainingScreen`). When `screen` is not the active tab, switching to it
/// closes any popup left open on another screen first.
fn open_responsibilities_for(screen: &str) -> Result<String, ToolError> {
    let step = "open staff responsibilities";
    if panel_open(screen)?
        && let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next()
        && has_resp_rows(&menu.path)?
    {
        return Ok(menu.path);
    }
    bridge::open_tab(Some(screen))?;
    wait_for_panel(step, screen)?;
    pause();
    press_action_tile(screen, step, RESP_TILE_ICON)?;
    let menu = wait_for(step, "the Responsibilities menu opening", || {
        let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next() else {
            return Ok(None);
        };
        Ok(has_resp_rows(&menu.path)?.then_some(menu.path))
    })?;
    Ok(menu)
}

/// The outer virtualised `SIScrollView` of a Responsibilities popup (excluding each group's inner
/// `StreamedObjectList_IndividualResponsibilities` scroll views).
fn outer_responsibilities_scroll(menu: &str) -> Result<Option<Element>, ToolError> {
    Ok(
        find(json!({"type": "SIScrollView", "under": menu, "limit": 12}))?
            .into_iter()
            .find(|el| el.shown && !el.under("StreamedObjectList_IndividualResponsibilities")),
    )
}

pub(crate) fn parse_responsibilities(texts: &[(Option<String>, String)]) -> Vec<Value> {
    parse_responsibilities_with_group(texts, None).0
}

pub(crate) fn parse_responsibilities_with_group(
    texts: &[(Option<String>, String)],
    initial_group: Option<String>,
) -> (Vec<Value>, Option<String>) {
    let mut group = initial_group;
    let mut items = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        match name.as_deref() {
            Some("ResponsibilityGroupName") => {
                group = Some(text.clone());
                i += 1;
            }
            Some("RespNameText") => {
                let mut description = None;
                let mut person = None;
                let mut job = None;
                let mut action = None;
                let mut j = i + 1;
                while j < texts.len() {
                    match texts[j].0.as_deref() {
                        Some("RespNameText") | Some("ResponsibilityGroupName") => break,
                        Some("RespDescription") => description = Some(texts[j].1.clone()),
                        Some("PersonName") => person = Some(texts[j].1.clone()),
                        Some("PersonJob") => job = Some(texts[j].1.clone()),
                        Some("text") if is_delegate_action(&texts[j].1) => {
                            action = Some(texts[j].1.clone());
                        }
                        _ => {}
                    }
                    j += 1;
                }
                items.push(json!({
                    "group": group,
                    "responsibility": text,
                    "description": description,
                    "person": person,
                    "job": job,
                    "action": action,
                }));
                i = j;
            }
            _ => i += 1,
        }
    }
    (items, group)
}

fn read_responsibilities_in_popup(menu: &str, area: &str) -> Result<Vec<Value>, ToolError> {
    let mut items: Vec<Value> = Vec::new();
    let mut last_group: Option<String> = None;
    let mut collect_viewport = || -> Result<(), ToolError> {
        let raw = shown(json!({"type": "SIText", "under": menu, "limit": 200}))?;
        let texts: Vec<(Option<String>, String)> = raw
            .into_iter()
            .filter_map(|el| {
                let text = plain(&el)?;
                Some((el.name, text))
            })
            .collect();
        let (batch, next_group) = parse_responsibilities_with_group(&texts, last_group.clone());
        last_group = next_group;
        for mut item in batch {
            item["area"] = json!(area);
            let resp = item["responsibility"].as_str();
            let grp = item["group"].as_str();
            if !items.iter().any(|existing| {
                existing["responsibility"].as_str() == resp && existing["group"].as_str() == grp
            }) {
                items.push(item);
            }
        }
        Ok(())
    };
    if let Some(scroll) = outer_responsibilities_scroll(menu)? {
        scan_list(&scroll.path, RESP_SCROLL_STEP, LIST_VIEWS, || {
            collect_viewport()?;
            Ok(None::<()>)
        })?;
    } else {
        collect_viewport()?;
    }
    Ok(items)
}

/// The `game_staff_responsibilities_read` tool: open each Responsibilities popup (`ClubScreen`,
/// `RecruitmentScreen`, `SquadScreen`, `TrainingScreen`), scroll its virtualised list, and read
/// every responsibility group, item, current assignee and available action ("Delegar" / "Assumir
/// controlo").
pub fn staff_responsibilities_read(_arguments: &Value) -> ToolResult {
    let mut items = Vec::new();
    for (area, screen) in RESP_SCREENS {
        let menu = open_responsibilities_for(screen)?;
        items.extend(read_responsibilities_in_popup(&menu, area)?);
    }
    Ok(json!({
        "count": items.len(),
        "responsibilities": items,
    }))
}

/// Search across all Responsibilities popups (scrolling each popup's outer virtualised list) until
/// a row matching `want` is in view and return `(menu_path, matched_name, action_button,
/// before_person)`. Exact matches take precedence over substring matches within a viewport.
fn locate_responsibility_action(
    want: &str,
) -> Result<(String, String, Element, Option<String>), ToolError> {
    let needle = want.to_lowercase();
    let find_in_viewport =
        |menu: &str| -> Result<Option<(String, Element, Option<String>)>, ToolError> {
            let raw = shown(json!({"type": "SIText", "under": menu, "limit": 200}))?;
            let exact_idx = raw.iter().position(|el| {
                el.name.as_deref() == Some("RespNameText")
                    && plain(el).is_some_and(|t| t.to_lowercase() == needle)
            });
            let found_idx = exact_idx.or_else(|| {
                raw.iter().position(|el| {
                    el.name.as_deref() == Some("RespNameText")
                        && plain(el).is_some_and(|t| t.to_lowercase().contains(&needle))
                })
            });
            let Some(start) = found_idx else {
                return Ok(None);
            };
            let matched_name = plain(&raw[start]).unwrap_or_default();
            let mut action_el: Option<Element> = None;
            let mut before_person = None;
            for el in &raw[start + 1..] {
                if matches!(
                    el.name.as_deref(),
                    Some("RespNameText") | Some("ResponsibilityGroupName")
                ) {
                    break;
                }
                if el.name.as_deref() == Some("PersonName") {
                    before_person = plain(el);
                }
                if el.name.as_deref() == Some("text")
                    && let Some(t) = plain(el)
                    && is_delegate_action(&t)
                {
                    action_el = Some(el.clone());
                    break;
                }
            }
            let Some(btn) = action_el else {
                return Err(not_confirmed(
                    "set responsibility",
                    format!("{matched_name:?} has no Delegar / Assumir controlo button"),
                ));
            };
            Ok(Some((matched_name, btn, before_person)))
        };

    for (_, screen) in RESP_SCREENS {
        let menu = open_responsibilities_for(screen)?;
        let found = if let Some(scroll) = outer_responsibilities_scroll(&menu)? {
            scan_list(&scroll.path, RESP_SCROLL_STEP, LIST_VIEWS, || {
                find_in_viewport(&menu)
            })?
        } else {
            find_in_viewport(&menu)?
        };
        if let Some((matched_name, btn, before_person)) = found {
            return Ok((menu, matched_name, btn, before_person));
        }
    }

    Err(ToolError::new(
        crate::reply::Code::NotFound,
        crate::reply::Backend::GameBridge,
        format!("no responsibility matches {want:?}"),
        "Call game_staff_responsibilities_read to see the available responsibilities.",
    ))
}

/// The `game_staff_responsibilities_set` tool: find a responsibility matching `responsibility`
/// across the Responsibilities popups (`ClubScreen`, `RecruitmentScreen`, `SquadScreen`,
/// `TrainingScreen`) and toggle it by pressing its "Delegar" / "Assumir controlo" button,
/// confirming by reading the assignee/action back.
pub fn staff_responsibilities_set(arguments: &Value) -> ToolResult {
    let want = arguments
        .get("responsibility")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "responsibility must be a non-empty name or substring",
                "Call game_staff_responsibilities_read to see the responsibility names.",
            )
        })?;
    let (menu, matched_name, btn, before_person) = locate_responsibility_action(want)?;
    let pressed_action = plain(&btn).unwrap_or_default();
    press(&btn)?;

    // Read the row back in the current viewport until its action flips: Delegar becomes Assumir
    // controlo and back.
    let (confirmed, after_item) = read_until(
        READ_BACK_TRIES,
        || {
            let after_texts: Vec<(Option<String>, String)> =
                shown(json!({"type": "SIText", "under": menu, "limit": 200}))?
                    .into_iter()
                    .filter_map(|el| {
                        let text = plain(&el)?;
                        Some((el.name, text))
                    })
                    .collect();
            Ok(parse_responsibilities(&after_texts)
                .into_iter()
                .find(|row| row["responsibility"] == json!(matched_name)))
        },
        |row: &Option<Value>| {
            row.as_ref()
                .and_then(|row| row["action"].as_str())
                .is_some_and(|action| action != pressed_action)
        },
    )?;
    if !confirmed {
        return Err(not_confirmed(
            "set responsibility",
            format!(
                "pressed {pressed_action:?} for {matched_name:?} but the row still reads {after_item:?}"
            ),
        ));
    }

    Ok(json!({
        "confirmed": true,
        "responsibility": matched_name,
        "pressed": pressed_action,
        "before_person": before_person,
        "after": after_item,
    }))
}

const ASSIGNABLE_STAFF: &str = "SIDropdown_AssignableStaff";

/// The responsibility rows whose name matches `want`: the exact name when one row has it, else
/// every row whose name contains it.
fn responsibility_matches<'a>(names: &'a [Element], want: &str) -> Vec<&'a Element> {
    let want = want.trim().to_lowercase();
    let named = |el: &&Element| plain(el).map(|text| text.to_lowercase());
    let exact: Vec<&Element> = names
        .iter()
        .filter(|el| named(el).is_some_and(|text| text == want))
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    names
        .iter()
        .filter(|el| named(el).is_some_and(|text| text.contains(&want)))
        .collect()
}

/// The dropdown of the row named by `name`: the one whose path shares the most segments with the
/// name's. Each row holds its name and its dropdown side by side.
fn row_dropdown<'a>(name: &Element, dropdowns: &'a [Element]) -> Option<&'a Element> {
    dropdowns
        .iter()
        .max_by_key(|dropdown| shared_segments(&name.path, &dropdown.path))
}

/// One responsibility row as the popup shows it: its name, its dropdown and who holds it.
#[derive(Clone, Debug, Default)]
struct RespRow {
    name: String,
    dropdown: Option<Element>,
    person: Option<String>,
    job: Option<String>,
}

fn responsibility_row(menu: &str, want: &str) -> Result<RespRow, ToolError> {
    let names = shown(json!({ "name": "RespNameText", "under": menu, "limit": 60 }))?;
    let matches = responsibility_matches(&names, want);
    let name = match matches.as_slice() {
        [one] => (*one).clone(),
        [] => {
            return Err(ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!("no responsibility matches {want:?}"),
                "Call game_staff_responsibilities_read to see the responsibility names; nothing was pressed.",
            ));
        }
        many => {
            let names: Vec<String> = many.iter().filter_map(|el| plain(el)).collect();
            return Err(ToolError::invalid(
                format!("{want:?} matches {} responsibilities", names.len()),
                "Pass one of the names exactly; nothing was pressed.",
            )
            .with_details(json!({ "matches": names })));
        }
    };
    let dropdowns = shown(json!({ "name": ASSIGNABLE_STAFF, "under": menu, "limit": 60 }))?;
    let dropdown = row_dropdown(&name, &dropdowns).cloned();
    let (person, job) = match &dropdown {
        Some(dropdown) => {
            let texts = shown(json!({ "type": "SIText", "under": dropdown.path, "limit": 8 }))?;
            let named = |wanted: &str| {
                texts
                    .iter()
                    .find(|el| el.name.as_deref() == Some(wanted))
                    .and_then(plain)
            };
            (named("PersonName"), named("PersonJob"))
        }
        None => (None, None),
    };
    Ok(RespRow {
        name: plain(&name).unwrap_or_default(),
        dropdown,
        person,
        job,
    })
}

/// The popup's own element (`FloatingElement`), whose last child is an open dropdown's list.
fn floating_menu() -> Result<Option<Element>, ToolError> {
    Ok(find(json!({ "name": MENU, "limit": 3 }))?
        .into_iter()
        .next())
}

/// The people an open responsibility dropdown offers: (name, job, the name's text to press).
fn assignable_options(menu: &Element) -> Result<Vec<(String, Option<String>, Element)>, ToolError> {
    if menu.children < 2 {
        return Ok(Vec::new());
    }
    let list = format!("{}/{}", menu.path, menu.children - 1);
    let texts = shown(json!({ "type": "SIText", "under": list, "limit": 120 }))?;
    let mut options: Vec<(String, Option<String>, Element)> = Vec::new();
    for el in texts {
        match el.name.as_deref() {
            Some("SIText-Person") => {
                if let Some(name) = plain(&el) {
                    options.push((name, None, el));
                }
            }
            Some("SIText-Job") => {
                if let Some(last) = options.last_mut()
                    && last.1.is_none()
                {
                    last.1 = plain(&el)
                        .map(|job| job.trim_matches(|c| c == '(' || c == ')').to_string());
                }
            }
            _ => {}
        }
    }
    Ok(options)
}

/// Close an open dropdown list by pressing the dropdown's own label (`SIDropdown.HideDropdown`).
fn close_assignable_list(dropdown: &Element) -> Result<bool, ToolError> {
    let open = |menu: &Option<Element>| menu.as_ref().is_some_and(|menu| menu.children > 1);
    if !open(&floating_menu()?) {
        return Ok(true);
    }
    if let Some(label) = shown(json!({ "type": "SIText", "under": dropdown.path, "limit": 8 }))?
        .into_iter()
        .find(|el| el.name.as_deref() == Some("PersonName"))
    {
        press(&label)?;
    }
    Ok(read_until(MENU_TRIES, floating_menu, |menu| !open(menu))?.0)
}

/// The popup's edit-session button under `anchor` ("ConfirmEnabled", "ResetEnabled").
fn edit_session_button(menu: &str, anchor: &str) -> Result<Option<Element>, ToolError> {
    Ok(
        shown(json!({ "type": "SIText", "under": menu, "limit": 200 }))?
            .into_iter()
            .find(|el| el.under("TeamSettingsEditSessionActionsButtons") && el.under(anchor)),
    )
}

fn scroll_to_responsibility_row(menu: &str, exact_name: &str) -> Result<RespRow, ToolError> {
    let find_exact = || -> Result<Option<RespRow>, ToolError> {
        let names = shown(json!({ "name": "RespNameText", "under": menu, "limit": 80 }))?;
        if names
            .iter()
            .any(|el| plain(el).as_deref() == Some(exact_name))
        {
            return Ok(Some(responsibility_row(menu, exact_name)?));
        }
        Ok(None)
    };
    let row = if let Some(scroll) = outer_responsibilities_scroll(menu)? {
        scan_list(&scroll.path, RESP_SCROLL_STEP, LIST_VIEWS, find_exact)?
    } else {
        find_exact()?
    };
    row.ok_or_else(|| {
        not_confirmed(
            "assign responsibility",
            format!("{exact_name:?} could not be scrolled into view"),
        )
    })
}

/// Locate the unique responsibility matching `want` across all four Responsibilities popups
/// (scrolling each popup's outer virtualised list), returning `(screen, menu, row)` with that row
/// visible in view so its dropdown can be pressed immediately.
fn locate_responsibility_for_assign(
    want: &str,
) -> Result<(&'static str, String, RespRow), ToolError> {
    let needle = want.trim().to_lowercase();
    let mut matches: Vec<(&'static str, String)> = Vec::new();
    for (_, screen) in RESP_SCREENS {
        let menu = open_responsibilities_for(screen)?;
        let mut collect = || -> Result<Option<(&'static str, String, RespRow)>, ToolError> {
            let names = shown(json!({ "name": "RespNameText", "under": menu, "limit": 80 }))?;
            for el in &names {
                let Some(text) = plain(el) else { continue };
                let lower = text.to_lowercase();
                if lower == needle {
                    let row = responsibility_row(&menu, &text)?;
                    return Ok(Some((screen, menu.clone(), row)));
                }
                if lower.contains(&needle)
                    && !matches
                        .iter()
                        .any(|(_, seen)| seen.eq_ignore_ascii_case(&text))
                {
                    matches.push((screen, text));
                }
            }
            Ok(None)
        };
        let exact = if let Some(scroll) = outer_responsibilities_scroll(&menu)? {
            scan_list(&scroll.path, RESP_SCROLL_STEP, LIST_VIEWS, collect)?
        } else {
            collect()?
        };
        if let Some(found) = exact {
            return Ok(found);
        }
    }

    match matches.as_slice() {
        [] => Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!("no responsibility matches {want:?}"),
            "Call game_staff_responsibilities_read to see the responsibility names; nothing was pressed.",
        )),
        [(screen, exact_name)] => {
            let menu = open_responsibilities_for(screen)?;
            let row = scroll_to_responsibility_row(&menu, exact_name)?;
            Ok((screen, menu, row))
        }
        many => {
            let names: Vec<String> = many.iter().map(|(_, n)| n.clone()).collect();
            Err(ToolError::invalid(
                format!("{want:?} matches {} responsibilities", names.len()),
                "Pass one of the names exactly; nothing was pressed.",
            )
            .with_details(json!({ "matches": names })))
        }
    }
}

/// The `game_staff_responsibility_assign` tool: give one responsibility to a named member of
/// staff through the row's dropdown in the Responsibilities popup, then Confirm the popup's edit.
pub fn staff_responsibility_assign(arguments: &Value) -> ToolResult {
    let text_arg = |key: &str| {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let want = text_arg("responsibility").ok_or_else(|| {
        ToolError::invalid(
            "responsibility is required",
            "Pass a responsibility's name from game_staff_responsibilities_read.",
        )
    })?;
    let person = text_arg("person").ok_or_else(|| {
        ToolError::invalid(
            "person is required",
            "Pass the staff member's name; without confirm the tool lists who the dropdown offers.",
        )
    })?;
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let step = "assign responsibility";

    let (screen, menu, row) = locate_responsibility_for_assign(want)?;
    let before = json!({ "person": row.person, "job": row.job });
    let Some(dropdown) = row.dropdown.clone() else {
        return Err(not_confirmed(
            step,
            format!("{:?} shows no staff dropdown", row.name),
        ));
    };
    if !dropdown.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{:?} cannot be reassigned: its dropdown is disabled", row.name),
            "The game fixes who holds it (for example the team selection of a side the manager does not run); nothing was pressed.",
        )
        .with_details(json!({ "responsibility": row.name, "before": before })));
    }
    if row
        .person
        .as_deref()
        .is_some_and(|held| same_name(held, person))
    {
        return Ok(json!({
            "responsibility": row.name,
            "confirmed": confirm,
            "changed": false,
            "before": before,
            "after": before,
        }));
    }

    press(&dropdown)?;
    let opened = poll_for(MENU_TRIES, || {
        Ok(floating_menu()?.filter(|menu| menu.children > 1))
    })?
    .ok_or_else(|| not_confirmed(step, format!("the dropdown of {:?} did not open", row.name)))?;
    let options = assignable_options(&opened)?;
    let offered: Vec<Value> = options
        .iter()
        .map(|(name, job, _)| json!({ "name": name, "job": job }))
        .collect();
    let choice = options
        .iter()
        .find(|(name, _, _)| same_name(name, person))
        .map(|(_, _, el)| el.clone());
    let Some(choice) = choice.filter(|_| confirm) else {
        let closed = close_assignable_list(&dropdown)?;
        if choice_missing(&options, person) {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!("the dropdown of {:?} does not offer {person:?}", row.name),
                "Pass one of the offered names; nothing was changed.",
            )
            .with_details(json!({ "offered": offered, "list_closed": closed })));
        }
        return Ok(json!({
            "responsibility": row.name,
            "confirmed": false,
            "changed": false,
            "before": before,
            "offered": offered,
            "list_closed": closed,
        }));
    };
    press(&choice)?;
    let (picked, after) = read_until(
        READ_BACK_TRIES,
        || responsibility_row(&menu, &row.name).map(Some),
        |after: &Option<RespRow>| {
            after
                .as_ref()
                .and_then(|after| after.person.as_deref())
                .is_some_and(|held| same_name(held, person))
        },
    )?;
    close_assignable_list(&dropdown)?;
    if !picked {
        // Undo whatever the press did before reporting it.
        if let Some(reset) = edit_session_button(&menu, "ResetEnabled")? {
            press(&reset)?;
        }
        return Err(not_confirmed(
            step,
            format!(
                "picking {person:?} for {:?} did not show in the row; Reset was pressed",
                row.name
            ),
        )
        .with_details(
            json!({ "after": after.map(|a| json!({ "person": a.person, "job": a.job })) }),
        ));
    }
    let confirm_button = edit_session_button(&menu, "ConfirmEnabled")?
        .ok_or_else(|| not_confirmed(step, "the popup shows no Confirm button"))?;
    press(&confirm_button)?;
    // Confirm closes the popup; read the row back from a fresh one.
    read_until(MENU_TRIES, floating_menu, |menu| {
        menu.as_ref().is_none_or(|menu| menu.children == 0)
    })?;
    let reopened = open_responsibilities_for(screen)?;
    let after = scroll_to_responsibility_row(&reopened, &row.name)?;
    let held = after
        .person
        .as_deref()
        .is_some_and(|held| same_name(held, person));
    let after = json!({ "person": after.person, "job": after.job });
    if !held {
        return Err(not_confirmed(
            step,
            format!("after Confirm, {:?} is not held by {person:?}", row.name),
        )
        .with_details(json!({ "before": before, "after": after })));
    }
    Ok(json!({
        "responsibility": row.name,
        "confirmed": true,
        "changed": true,
        "before": before,
        "after": after,
    }))
}

fn choice_missing(options: &[(String, Option<String>, Element)], person: &str) -> bool {
    !options.iter().any(|(name, _, _)| same_name(name, person))
}

fn match_label_score(label: &str, query: &str) -> Option<u8> {
    let l = label.trim().to_lowercase();
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    if l == q {
        Some(2)
    } else if l.contains(&q) {
        Some(1)
    } else {
        None
    }
}

pub(super) fn dropdown_rows_under(
    menu_child_path: &str,
) -> Result<Vec<(String, Element, Option<Element>)>, ToolError> {
    let rows = find(json!({ "type": "DropdownRow", "under": menu_child_path, "limit": 50 }))?;
    let mut out = Vec::new();
    for row in rows {
        if !row.shown {
            continue;
        }
        let label = shown(json!({ "type": "SIText", "under": row.path, "limit": 10 }))?
            .into_iter()
            .find(|t| t.name.as_deref() != Some("TooltipLabel") && plain(t).is_some());
        let Some(label_el) = label else {
            continue;
        };
        let Some(text) = plain(&label_el) else {
            continue;
        };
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

fn open_board_request_menu(vision_root: &str) -> Result<Element, ToolError> {
    let button = wait_for(CLUB_VISION_CARD, "MakeBoardRequestButton showing", || {
        Ok(find(json!({
            "name": MAKE_BOARD_REQUEST_BUTTON,
            "under": vision_root,
            "limit": 5,
        }))?
        .into_iter()
        .find(|el| el.shown))
    })?;
    // Press the label inside MakeBoardRequestButton so SIDropdown.ShowDropdown triggers cleanly.
    let target = shown(json!({ "type": "SIText", "under": button.path, "limit": 5 }))?
        .into_iter()
        .next()
        .unwrap_or(button);
    press(&target)?;
    wait_for(CLUB_VISION_CARD, "board request menu opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    })
}

/// The `game_board_request_make` tool: list available board requests under `ClubVisionCard` ->
/// "Fazer Pedido à Direcção" (expanding each category's `ChildDropdown` submenu), or submit a
/// matching request and confirm the resulting `GenericModalDialog`.
pub fn board_request_make(arguments: &Value) -> ToolResult {
    let want_request = arguments
        .get("request")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_category = arguments
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let vision_root = open_club_vision()?;
    let menu = open_board_request_menu(&vision_root)?;
    let root_menu_path = format!("{}/0", menu.path);
    let top_rows = dropdown_rows_under(&root_menu_path)?;

    let mut categories_out: Vec<Value> = Vec::new();
    let mut flat_requests: Vec<Value> = Vec::new();

    // Candidate to submit: (score, category_name, label_text, optional_child_dd_to_reopen, item_element)
    let mut best_match: Option<(u8, Option<String>, String, Option<Element>, Element)> = None;

    for (top_label, top_el, child_dd) in top_rows {
        if let Some(cat_filter) = want_category {
            if match_label_score(&top_label, cat_filter).is_none() {
                continue;
            }
        }
        if let Some(dd) = child_dd {
            // Category with nested submenu.
            press(&dd)?;
            let sub_menu = wait_for(CLUB_VISION_CARD, "board request submenu opening", || {
                let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown)
                else {
                    return Ok(None);
                };
                if m.children >= 2 {
                    Ok(Some(format!("{}/{}", m.path, m.children - 1)))
                } else {
                    Ok(None)
                }
            })?;
            let sub_rows = dropdown_rows_under(&sub_menu)?;
            let mut sub_names = Vec::new();
            for (sub_label, sub_el, _) in sub_rows {
                sub_names.push(sub_label.clone());
                flat_requests.push(json!({
                    "category": top_label,
                    "request": sub_label,
                }));
                if let Some(q) = want_request {
                    if let Some(score) = match_label_score(&sub_label, q) {
                        if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                            best_match = Some((
                                score,
                                Some(top_label.clone()),
                                sub_label,
                                Some(dd.clone()),
                                sub_el,
                            ));
                        }
                    }
                }
            }
            categories_out.push(json!({
                "category": top_label,
                "requests": sub_names,
            }));
        } else {
            // Direct top-level leaf request.
            flat_requests.push(json!({
                "category": null,
                "request": top_label,
            }));
            categories_out.push(json!({
                "category": null,
                "requests": [top_label],
            }));
            if let Some(q) = want_request {
                if let Some(score) = match_label_score(&top_label, q) {
                    if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best_match = Some((score, None, top_label, None, top_el));
                    }
                }
            }
        }
    }

    let Some(want) = want_request else {
        return Ok(json!({
            "submitted": false,
            "count": flat_requests.len(),
            "categories": categories_out,
            "requests": flat_requests,
            "note": "Pass `request` (and optionally `category`) to submit one of these board requests.",
        }));
    };

    let Some((_, matched_cat, matched_req, reopen_dd, matched_el)) = best_match else {
        return Err(ToolError::invalid(
            format!("no board request matching \"{want}\""),
            format!(
                "Available requests: {}",
                flat_requests
                    .iter()
                    .filter_map(|v| v["request"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    };

    // If the match was inside a submenu and we scanned other categories afterwards, re-open its
    // submenu so the element path is live and shown before pressing.
    let target_el = if let Some(dd) = reopen_dd {
        press(&dd)?;
        let sub_menu = wait_for(CLUB_VISION_CARD, "board request submenu reopening", || {
            let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown)
            else {
                return Ok(None);
            };
            if m.children >= 2 {
                Ok(Some(format!("{}/{}", m.path, m.children - 1)))
            } else {
                Ok(None)
            }
        })?;
        dropdown_rows_under(&sub_menu)?
            .into_iter()
            .find(|(label, _, _)| label == &matched_req)
            .map(|(_, el, _)| el)
            .unwrap_or(matched_el)
    } else {
        matched_el
    };

    press(&target_el)?;
    pause();

    // Handle confirmation/acknowledgement modal dialog if one opened.
    let mut dialog_title: Option<String> = None;
    let mut dialog_message: Option<String> = None;
    let mut dialog_confirmed = false;
    if panel_open(MODAL_DIALOG)? {
        if let Some(modal) = find(json!({ "name": MODAL_DIALOG, "limit": 3 }))?
            .into_iter()
            .next()
        {
            let modal_texts = shown(json!({ "type": "SIText", "under": modal.path, "limit": 30 }))?;
            for t in &modal_texts {
                match t.name.as_deref() {
                    Some("dialog-title") => dialog_title = plain(t),
                    Some("dialog-description") => dialog_message = plain(t),
                    _ => {}
                }
            }
            if let Some(ok_btn) = crate::game::career::dialog_button(&modal_texts, true) {
                press(&ok_btn)?;
                dialog_confirmed = panel_closes(MODAL_DIALOG, MODAL_TRIES)?;
            }
        }
    }

    Ok(json!({
        "submitted": true,
        "category": matched_cat,
        "request": matched_req,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_confirmed": dialog_confirmed,
    }))
}

const RECRUITMENT_SCREEN: &str = "RecruitmentScreen";
const JOB_CENTRE_CARD: &str = "JobCentreCard";
const CLUB_ALL_STAFF_TOOL: &str = "ClubAllStaffTool";
const NON_PLAYER_REPORT: &str = "NonPlayerReport";
const STAFF_RECRUITMENT_LABELS: [&str; 2] = ["recrutamento de equipa técnica", "staff recruitment"];
const JOB_ADVERTS_LABELS: [&str; 2] = ["anúncios para elementos da equipa técnica", "job centre"];
const STAFF_TAB_LABELS: [&str; 2] = ["equipa técnica", "staff"];
const ALL_STAFF_TAB_LABELS: [&str; 2] = ["todos os funcionários", "all staff"];
const CONTRACT_TAB_LABELS: [&str; 2] = ["contrato", "contract"];
const TERMINATE_LABELS: [&str; 2] = ["terminar contrato", "terminate contract"];
/// The menu builds this entry's text from game data: neither language's text has a label id, and
/// its `DropdownRow` carries no name or class the other entries lack (#50).
const MUTUAL_LABELS: [&str; 2] = ["rescisão amigável", "mutual termination"];

/// Whether `text` is the responsibility row's delegate or take-control button.
fn is_delegate_action(text: &str) -> bool {
    is_label(text, &["delegar", "delegate"])
        || contains_label(text, &["assumir controlo", "take control"])
}

fn matches_any_label(text: &str, labels: &[&str]) -> bool {
    crate::game::labels::contains_label(text, labels)
}

/// Open RecruitmentScreen's "Recrutamento de Equipa Técnica" menu and return the path of the
/// menu level that lists its entries. A wide window shows it on the bar as a dropdown; a narrow
/// one folds it under "Mais", where it is a submenu.
fn staff_recruitment_menu(step: &str) -> Result<String, ToolError> {
    let (target, folded) = wait_for(step, "Staff Recruitment or the More tab", || {
        if let Some(entry) = nav_entry(&STAFF_RECRUITMENT_LABELS)? {
            return Ok(Some((entry, false)));
        }
        Ok(more_tab()?.map(|more| (more, true)))
    })?;
    press(&target)?;
    if folded {
        let menu = wait_for(step, "More menu opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
        let Some((_, _, Some(child_dd))) = top_rows
            .into_iter()
            .find(|(label, _, _)| matches_any_label(label, &STAFF_RECRUITMENT_LABELS))
        else {
            return Err(not_confirmed(
                step,
                "Staff Recruitment submenu not found under RecruitmentScreen -> More",
            ));
        };
        press(&child_dd)?;
    }
    // Folded, the submenu opens as the menu's second level; on the bar, as its only one.
    let levels = if folded { 2 } else { 1 };
    wait_for(step, "Staff Recruitment menu opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children >= levels)
            .map(|m| format!("{}/{}", m.path, m.children - 1)))
    })
}

fn open_job_centre() -> Result<String, ToolError> {
    if !panel_open(JOB_CENTRE_CARD)? && !open_by_event(RECRUITMENT_SCREEN, JOB_CENTRE_CARD)? {
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(JOB_CENTRE_CARD, RECRUITMENT_SCREEN)?;
        pause();
        let sub_menu = staff_recruitment_menu(JOB_CENTRE_CARD)?;
        let advert_entry = dropdown_rows_under(&sub_menu)?
            .into_iter()
            .find(|(label, _, _)| matches_any_label(label, &JOB_ADVERTS_LABELS))
            .map(|(_, el, _)| el)
            .ok_or_else(|| {
                not_confirmed(
                    JOB_CENTRE_CARD,
                    "Job Adverts entry not found under Staff Recruitment submenu",
                )
            })?;
        press(&advert_entry)?;
        wait_for_panel(JOB_CENTRE_CARD, JOB_CENTRE_CARD)?;
        pause();
    }
    find(json!({ "name": JOB_CENTRE_CARD, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(JOB_CENTRE_CARD, "JobCentreCard not found in UI tree"))
}

pub(crate) fn wait_for_modal_and_handle(
    confirm: bool,
) -> Result<(Option<String>, Option<String>, bool), ToolError> {
    let Some(modal) = wait_for_modal()? else {
        return Ok((None, None, false));
    };
    let closed = answer_modal(&modal, confirm)?;
    Ok((modal.title, modal.message, closed))
}

/// A `GenericModalDialog` the game shows: its title, its message, and its texts (the buttons
/// among them).
pub(crate) struct Modal {
    pub(crate) title: Option<String>,
    pub(crate) message: Option<String>,
    texts: Vec<Element>,
}

/// Wait for the game's modal dialog and read it, answering nothing. `None` when no dialog opens.
pub(crate) fn wait_for_modal() -> Result<Option<Modal>, ToolError> {
    if !panel_opens(MODAL_DIALOG, 10)? {
        return Ok(None);
    }
    let Some(modal) = find(json!({ "name": MODAL_DIALOG, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    let texts = shown(json!({ "type": "SIText", "under": modal.path, "limit": 30 }))?;
    let mut title = None;
    let mut message = None;
    for t in &texts {
        match t.name.as_deref() {
            Some("dialog-title") => title = plain(t),
            Some("dialog-description") => message = plain(t),
            _ => {}
        }
    }
    Ok(Some(Modal {
        title,
        message,
        texts,
    }))
}

/// Answer `modal` with its confirm button (`confirm`) or its cancel button, and return whether
/// the dialog closed. `false` when the dialog has no such button.
pub(crate) fn answer_modal(modal: &Modal, confirm: bool) -> Result<bool, ToolError> {
    let Some(button) = crate::game::career::dialog_button(&modal.texts, confirm) else {
        return Ok(false);
    };
    press(&button)?;
    panel_closes(MODAL_DIALOG, 10)
}

/// The `game_staff_advert_place` tool: open `JobCentreCard` (`RecruitmentScreen` -> Mais ->
/// Recrutamento de Equipa Técnica -> Anúncios), list available roles under `Colocar Anúncio`
/// (`place-advert-action-button`), or place a job advert for a matching `role` (and optional
/// `department`) and confirm the resulting `GenericModalDialog`.
pub fn staff_advert_place(arguments: &Value) -> ToolResult {
    let want_role = arguments
        .get("role")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_dept = arguments
        .get("department")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let root = open_job_centre()?;
    let advert_wrap = wait_for(
        JOB_CENTRE_CARD,
        "place-advert-action-button showing",
        || {
            Ok(find(json!({
                "name": "place-advert-action-button",
                "under": root,
                "limit": 5,
            }))?
            .into_iter()
            .find(|el| el.shown))
        },
    )?;
    let advert_btn = shown(json!({ "type": "SIText", "under": advert_wrap.path, "limit": 5 }))?
        .into_iter()
        .next()
        .unwrap_or(advert_wrap);
    press(&advert_btn)?;

    let menu = wait_for(JOB_CENTRE_CARD, "Colocar Anúncio dropdown opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    })?;
    let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;

    let mut departments_out: Vec<Value> = Vec::new();
    let mut flat_roles: Vec<Value> = Vec::new();
    let mut best_match: Option<(u8, Option<String>, String, Option<Element>, Element)> = None;

    for (dept_label, dept_el, child_dd) in top_rows {
        if let Some(df) = want_dept {
            if match_label_score(&dept_label, df).is_none() {
                continue;
            }
        }
        if let Some(dd) = child_dd {
            press(&dd)?;
            let sub_menu = wait_for(
                JOB_CENTRE_CARD,
                "job advert department submenu opening",
                || {
                    let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
                        .into_iter()
                        .find(|el| el.shown)
                    else {
                        return Ok(None);
                    };
                    if m.children >= 2 {
                        Ok(Some(format!("{}/{}", m.path, m.children - 1)))
                    } else {
                        Ok(None)
                    }
                },
            )?;
            let sub_rows = dropdown_rows_under(&sub_menu)?;
            let mut role_names = Vec::new();
            for (role_label, role_el, _) in sub_rows {
                role_names.push(role_label.clone());
                flat_roles.push(json!({
                    "department": dept_label,
                    "role": role_label,
                }));
                if let Some(q) = want_role {
                    if let Some(score) = match_label_score(&role_label, q) {
                        if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                            best_match = Some((
                                score,
                                Some(dept_label.clone()),
                                role_label,
                                Some(dd.clone()),
                                role_el,
                            ));
                        }
                    }
                }
            }
            departments_out.push(json!({
                "department": dept_label,
                "roles": role_names,
            }));
        } else {
            flat_roles.push(json!({
                "department": null,
                "role": dept_label,
            }));
            if let Some(q) = want_role {
                if let Some(score) = match_label_score(&dept_label, q) {
                    if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best_match = Some((score, None, dept_label, None, dept_el));
                    }
                }
            }
        }
    }

    let Some(want) = want_role else {
        return Ok(json!({
            "placed": false,
            "count": flat_roles.len(),
            "departments": departments_out,
            "roles": flat_roles,
            "note": "Pass `role` (and optionally `department`) to place a job advert.",
        }));
    };

    let Some((_, matched_dept, matched_role, reopen_dd, matched_el)) = best_match else {
        return Err(ToolError::invalid(
            format!("no staff role matching \"{want}\""),
            format!(
                "Available roles: {}",
                flat_roles
                    .iter()
                    .filter_map(|v| v["role"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    };

    let target_el = if let Some(dd) = reopen_dd {
        press(&dd)?;
        let sub_menu = wait_for(JOB_CENTRE_CARD, "job advert submenu reopening", || {
            let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown)
            else {
                return Ok(None);
            };
            if m.children >= 2 {
                Ok(Some(format!("{}/{}", m.path, m.children - 1)))
            } else {
                Ok(None)
            }
        })?;
        dropdown_rows_under(&sub_menu)?
            .into_iter()
            .find(|(label, _, _)| label == &matched_role)
            .map(|(_, el, _)| el)
            .unwrap_or(matched_el)
    } else {
        matched_el
    };

    press(&target_el)?;
    let (dialog_title, dialog_message, dialog_confirmed) = wait_for_modal_and_handle(true)?;

    Ok(json!({
        "placed": true,
        "department": matched_dept,
        "role": matched_role,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_confirmed": dialog_confirmed,
    }))
}

/// The label path to `ClubAllStaffTool`, behind the event: the Equipa Técnica tab on
/// `ClubScreen`.
fn open_all_staff_by_label() -> Result<(), ToolError> {
    let staff_tab = wait_for(
        CLUB_ALL_STAFF_TOOL,
        "Equipa Técnica tab on ClubScreen",
        || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &STAFF_TAB_LABELS))
                }))
        },
    )?;
    press(&staff_tab)?;
    wait_for_panel(CLUB_ALL_STAFF_TOOL, CLUB_ALL_STAFF_TOOL)?;
    pause();
    Ok(())
}

/// The `game_staff_dismiss` tool: open a club staff member's `NonPlayerReport` via
/// `ClubScreen` -> Equipa Técnica (`ClubAllStaffTool`) -> Todos os Funcionários, open their
/// Contrato menu, trigger "Terminar Contrato" (`mode: terminate`) or "Rescisão Amigável"
/// (`mode: mutual`), and confirm (`confirm: true`) or cancel (`confirm: false`, default) the
/// confirmation `GenericModalDialog`.
pub fn staff_dismiss(arguments: &Value) -> ToolResult {
    let staff = arguments
        .get("staff")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "staff is required",
                "Pass the staff member's name (for example from save_staff_list).",
            )
        })?;
    let mode = arguments
        .get("mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(str::to_lowercase)
        .unwrap_or_else(|| "terminate".to_string());
    if mode != "terminate" && mode != "mutual" {
        return Err(ToolError::invalid(
            format!("unknown mode {mode:?}"),
            "Pass mode as \"terminate\" or \"mutual\".",
        ));
    }
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    // Always bring ClubScreen to front, then open Equipa Técnica -> Todos os Funcionários.
    bridge::open_tab(Some(CLUB_SCREEN))?;
    wait_for_panel(CLUB_ALL_STAFF_TOOL, CLUB_SCREEN)?;
    pause();
    if !open_by_event(CLUB_SCREEN, CLUB_ALL_STAFF_TOOL)? {
        open_all_staff_by_label()?;
    }

    let all_staff_root = find(json!({ "name": CLUB_ALL_STAFF_TOOL, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(CLUB_ALL_STAFF_TOOL, "ClubAllStaffTool not found"))?;
    let all_tab = wait_for(CLUB_ALL_STAFF_TOOL, "Todos os Funcionários tab", || {
        Ok(shown(json!({
            "name": "navigation-tab-title-text",
            "under": all_staff_root,
            "limit": 20,
        }))?
        .into_iter()
        .find(|el| {
            plain(el)
                .as_deref()
                .is_some_and(|s| matches_any_label(s, &ALL_STAFF_TAB_LABELS))
        }))
    })?;
    press(&all_tab)?;
    pause();

    let staff_link = wait_for(
        CLUB_ALL_STAFF_TOOL,
        "staff link in StaffContractsTable",
        || {
            // Only link texts: the whole tool holds more texts than ui_find returns (200), which
            // hid the table's later rows.
            let texts = shown(json!({
                "type": "SIText",
                "under": all_staff_root,
                "text": "link=\"0\"",
                "limit": 200,
            }))?;
            let mut best: Option<(u8, String, Element)> = None;
            for el in texts {
                if !el.under("StaffContractsTable") {
                    continue;
                }
                if !el.text.as_deref().is_some_and(|t| t.contains("link=\"0\"")) {
                    continue;
                }
                let Some(name) = plain(&el) else {
                    continue;
                };
                if let Some(score) = match_label_score(&name, staff) {
                    if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best = Some((score, name, el));
                    }
                }
            }
            Ok(best.map(|(_, name, el)| (name, el)))
        },
    )?;
    let (matched_name, link_el) = staff_link;

    bridge::ui_follow_link(&link_el.path, None, 0)?;
    wait_for_panel(NON_PLAYER_REPORT, NON_PLAYER_REPORT)?;
    pause();

    // Open Contrato dropdown on NonPlayerReport.
    let contract_tab = wait_for(NON_PLAYER_REPORT, "Contrato tab on NonPlayerReport", || {
        Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
            .into_iter()
            .find(|el| {
                el.under(SECONDARY_TABS)
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, &CONTRACT_TAB_LABELS))
            }))
    })?;
    press(&contract_tab)?;
    let menu = wait_for(NON_PLAYER_REPORT, "Contrato dropdown opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    })?;
    let rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
    // Prefer the bound `FMSubtabActionEntry` action id via `ui_bindings(subtabs: true)` so the
    // entry is located independently of client language (#93), falling back to label matching on
    // older bridges.
    let action_id = if mode == "mutual" {
        "PersonMutualTerminationContract"
    } else {
        "PersonReleaseClubFreeTransfer"
    };
    let bound_label = crate::game::ui::subtab_action_label(action_id)?;
    let target_labels: &[&str] = if mode == "mutual" {
        &MUTUAL_LABELS
    } else {
        &TERMINATE_LABELS
    };
    let Some((matched_entry, entry_el, _)) = rows.into_iter().find(|(label, _, _)| {
        bound_label
            .as_deref()
            .is_some_and(|want| label.eq_ignore_ascii_case(want))
            || (bound_label.is_none() && matches_any_label(label, target_labels))
    }) else {
        return Err(not_confirmed(
            NON_PLAYER_REPORT,
            format!("Contrato menu for {matched_name} has no {mode} entry"),
        ));
    };

    press(&entry_el)?;
    let (dialog_title, dialog_message, dialog_closed) = wait_for_modal_and_handle(confirm)?;

    Ok(json!({
        "staff": matched_name,
        "mode": mode,
        "entry": matched_entry,
        "confirmed": confirm,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_closed": dialog_closed,
    }))
}

const PLAYER_REPORT: &str = "PlayerReport";
const QUICK_CHAT_CARD: &str = "QuickChatDynamicCard";
const PERSONAL_DETAILS_LABELS: [&str; 1] = ["dados pessoais"];
const INTERACTION_LABELS: [&str; 2] = ["interacção", "interaction"];
/// The container that holds a quick chat's exit button once the player has answered.
const QUICK_CHAT_EXIT: &str = "ExitButtonsVisible";

fn open_squad_player_report(player: &str) -> Result<String, ToolError> {
    // Always open from SquadScreen so we pick our own player rather than a namesake from the
    // global player database.
    bridge::open_tab(Some(SQUAD_SCREEN))?;
    wait_for_panel(PLAYER_REPORT, SQUAD_SCREEN)?;
    pause();
    let (matched_name, link_el) =
        wait_for(PLAYER_REPORT, "squad player link on SquadScreen", || {
            let texts = shown(json!({ "name": "primary-text", "limit": 200 }))?;
            let mut best: Option<(u8, String, Element)> = None;
            for el in texts {
                if !el.under("player-name-button-template") {
                    continue;
                }
                if !el.text.as_deref().is_some_and(|t| t.contains("link=\"0\"")) {
                    continue;
                }
                let Some(name) = plain(&el) else {
                    continue;
                };
                if let Some(score) = match_label_score(&name, player) {
                    if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best = Some((score, name, el));
                    }
                }
            }
            Ok(best.map(|(_, name, el)| (name, el)))
        })?;
    bridge::ui_follow_link(&link_el.path, None, 0)?;
    wait_for_panel(PLAYER_REPORT, PLAYER_REPORT)?;
    pause();
    Ok(matched_name)
}

fn read_quick_chat_state(
    card_path: &str,
) -> Result<
    (
        Option<String>,
        Vec<String>,
        Vec<(String, Element)>,
        Option<Element>,
    ),
    ToolError,
> {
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
        } else if el.under("SpeakToMeetingAnswerActionButton") && el.name.as_deref() == Some("text")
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
    Ok((body_language, bubbles, choices, exit_btn))
}

/// The `game_player_talk` tool: open a squad player's `PlayerReport` -> Dados Pessoais ->
/// Interacção, list available interaction categories/topics (when `topic` is omitted), or start a
/// `QuickChatDynamicCard` conversation for `topic` and optionally step through `choices` (1-based
/// indices or substrings) / `auto: true` until "Terminar conversa".
pub fn player_talk(arguments: &Value) -> ToolResult {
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
    let want_category = arguments
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_topic = arguments
        .get("topic")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let auto = arguments
        .get("auto")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let choices_arg: Vec<Value> = arguments
        .get("choices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut matched_player = player.to_string();
    let mut matched_cat_name: Option<String> = None;
    let mut matched_topic_name: Option<String> = None;

    if !panel_open(QUICK_CHAT_CARD)? {
        matched_player = open_squad_player_report(player)?;
        let dp_tab = wait_for(PLAYER_REPORT, "Dados Pessoais tab on PlayerReport", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &PERSONAL_DETAILS_LABELS))
                }))
        })?;
        press(&dp_tab)?;
        let menu = wait_for(PLAYER_REPORT, "Dados Pessoais dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
        let Some((_, _, Some(inter_dd))) = top_rows
            .into_iter()
            .find(|(label, _, _)| matches_any_label(label, &INTERACTION_LABELS))
        else {
            return Err(not_confirmed(
                PLAYER_REPORT,
                format!("Dados Pessoais menu for {matched_player} has no Interacção submenu"),
            ));
        };
        press(&inter_dd)?;
        let inter_menu = wait_for(PLAYER_REPORT, "Interacção submenu opening", || {
            let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown)
            else {
                return Ok(None);
            };
            if m.children >= 2 {
                Ok(Some(format!("{}/{}", m.path, m.children - 1)))
            } else {
                Ok(None)
            }
        })?;
        let cat_rows = dropdown_rows_under(&inter_menu)?;
        let mut categories_out: Vec<Value> = Vec::new();
        let mut flat_topics: Vec<Value> = Vec::new();
        let mut best_match: Option<(u8, Option<String>, String, Option<Element>, Element)> = None;

        for (cat_label, cat_el, cat_dd) in cat_rows {
            if let Some(cf) = want_category {
                if match_label_score(&cat_label, cf).is_none() {
                    continue;
                }
            }
            if let Some(dd) = cat_dd {
                press(&dd)?;
                let topic_menu = wait_for(
                    PLAYER_REPORT,
                    "Interacção category submenu opening",
                    || {
                        let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
                            .into_iter()
                            .find(|el| el.shown)
                        else {
                            return Ok(None);
                        };
                        if m.children >= 3 {
                            Ok(Some(format!("{}/{}", m.path, m.children - 1)))
                        } else {
                            Ok(None)
                        }
                    },
                )?;
                let topic_rows = dropdown_rows_under(&topic_menu)?;
                let mut topic_names = Vec::new();
                for (topic_label, topic_el, _) in topic_rows {
                    topic_names.push(topic_label.clone());
                    flat_topics.push(json!({
                        "category": cat_label,
                        "topic": topic_label,
                    }));
                    if let Some(q) = want_topic {
                        if let Some(score) = match_label_score(&topic_label, q) {
                            if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                                best_match = Some((
                                    score,
                                    Some(cat_label.clone()),
                                    topic_label,
                                    Some(dd.clone()),
                                    topic_el,
                                ));
                            }
                        }
                    }
                }
                categories_out.push(json!({
                    "category": cat_label,
                    "topics": topic_names,
                }));
            } else {
                flat_topics.push(json!({
                    "category": null,
                    "topic": cat_label,
                }));
                if let Some(q) = want_topic {
                    if let Some(score) = match_label_score(&cat_label, q) {
                        if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                            best_match = Some((score, None, cat_label, None, cat_el));
                        }
                    }
                }
            }
        }

        let Some(want) = want_topic else {
            return Ok(json!({
                "started": false,
                "player": matched_player,
                "count": flat_topics.len(),
                "categories": categories_out,
                "topics": flat_topics,
                "note": "Pass `topic` (and optionally `choices` or `auto: true`) to start a conversation.",
            }));
        };

        let Some((_, m_cat, m_topic, reopen_dd, m_el)) = best_match else {
            return Err(ToolError::invalid(
                format!("no interaction topic matching \"{want}\""),
                format!(
                    "Available topics: {}",
                    flat_topics
                        .iter()
                        .filter_map(|v| v["topic"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        };
        matched_cat_name = m_cat;
        matched_topic_name = Some(m_topic.clone());

        let target_el = if let Some(dd) = reopen_dd {
            press(&dd)?;
            let topic_menu = wait_for(
                PLAYER_REPORT,
                "Interacção topic submenu reopening",
                || {
                    let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
                        .into_iter()
                        .find(|el| el.shown)
                    else {
                        return Ok(None);
                    };
                    if m.children >= 3 {
                        Ok(Some(format!("{}/{}", m.path, m.children - 1)))
                    } else {
                        Ok(None)
                    }
                },
            )?;
            dropdown_rows_under(&topic_menu)?
                .into_iter()
                .find(|(label, _, _)| label == &m_topic)
                .map(|(_, el, _)| el)
                .unwrap_or(m_el)
        } else {
            m_el
        };

        press(&target_el)?;
        wait_for_panel(QUICK_CHAT_CARD, QUICK_CHAT_CARD)?;
        pause();
    }

    let card_path = find(json!({ "name": QUICK_CHAT_CARD, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(QUICK_CHAT_CARD, "QuickChatDynamicCard not found"))?;

    let mut transcript: Vec<Value> = Vec::new();
    let mut choice_iter = choices_arg.into_iter();

    for _round in 0..QUICK_CHAT_ROUNDS {
        let (body_language, bubbles, choices, exit_btn) = read_quick_chat_state(&card_path)?;
        if choices.is_empty() {
            let mut closed = false;
            if let Some(exit_el) = exit_btn {
                press(&exit_el)?;
                for _ in 0..10 {
                    pause();
                    if !panel_open(QUICK_CHAT_CARD)? {
                        closed = true;
                        break;
                    }
                }
            }
            return Ok(json!({
                "started": true,
                "finished": closed,
                "player": matched_player,
                "category": matched_cat_name,
                "topic": matched_topic_name,
                "body_language": body_language,
                "bubbles": bubbles,
                "transcript": transcript,
            }));
        }

        let next_pick = choice_iter.next();
        let pick_idx = match next_pick {
            Some(ref v) => {
                if let Some(n) = v.as_u64() {
                    let idx = (n as usize).saturating_sub(1);
                    if idx >= choices.len() {
                        return Err(ToolError::invalid(
                            format!("choice {n} out of range (1..={})", choices.len()),
                            "Pass a 1-based index or substring of one of the available choices.",
                        ));
                    }
                    Some(idx)
                } else if let Some(s) = v.as_str() {
                    let q = s.trim().to_lowercase();
                    choices
                        .iter()
                        .position(|(label, _)| label.to_lowercase().contains(&q))
                        .ok_or_else(|| {
                            ToolError::invalid(
                                format!("no choice matching {s:?}"),
                                "Call game_player_talk without choices to read the exact options.",
                            )
                        })
                        .map(Some)?
                } else {
                    return Err(ToolError::invalid(
                        "each choice must be a 1-based integer or string",
                        "Pass choices as [1] or [\"conduta\"].",
                    ));
                }
            }
            None if auto => Some(0),
            None => None,
        };

        let Some(idx) = pick_idx else {
            let option_list: Vec<Value> = choices
                .iter()
                .enumerate()
                .map(|(i, (label, _))| json!({ "index": i + 1, "text": label }))
                .collect();
            return Ok(json!({
                "started": true,
                "finished": false,
                "player": matched_player,
                "category": matched_cat_name,
                "topic": matched_topic_name,
                "body_language": body_language,
                "bubbles": bubbles,
                "choices": option_list,
                "transcript": transcript,
                "note": "QuickChatDynamicCard is open; call game_player_talk again with `choices` (1-based index or substring) or `auto: true`.",
            }));
        };

        let (chosen_text, chosen_el) = choices[idx].clone();
        press(&chosen_el)?;
        pause();
        pause();
        transcript.push(json!({
            "index": idx + 1,
            "said": chosen_text,
        }));
        if !panel_open(QUICK_CHAT_CARD)? {
            return Ok(json!({
                "started": true,
                "finished": true,
                "player": matched_player,
                "category": matched_cat_name,
                "topic": matched_topic_name,
                "transcript": transcript,
            }));
        }
    }
    Err(not_confirmed(
        QUICK_CHAT_CARD,
        format!(
            "the conversation was still open after {QUICK_CHAT_ROUNDS} answers; \
             a press may not have advanced it"
        ),
    ))
}

/// How many answers one conversation may take before the tool gives up. A conversation ends in
/// a handful; this only stops `auto: true` pressing forever when a press does not advance it.
const QUICK_CHAT_ROUNDS: usize = 30;

const STAFF_SEARCH_REPORT: &str = "StaffSearchReport";
const STAFF_DB_LABELS: [&str; 1] = ["base de dados da equipa técnica"];
const APPROACH_SIGN_LABELS: [&str; 3] = [
    "abordar para assinar",
    "approach to sign",
    "oferecer contrato",
];

/// The `game_staff_hire` tool: open `StaffSearchReport` (`RecruitmentScreen` -> Mais ->
/// Recrutamento de Equipa Técnica -> Base de dados da equipa técnica), locate `staff` (using
/// `PlayerSearchConditionFiltersCard` if not already visible), open `NonPlayerReport` ->
/// Contrato -> "Abordar Para Assinar" to launch `ContractNegotiationTool`, and return the live
/// contract terms via `game_contract_negotiate` (optionally passing `action`/`wage` directly).
pub fn staff_hire(arguments: &Value) -> ToolResult {
    let staff = arguments
        .get("staff")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "staff is required",
                "Pass the staff member's name (for example from save_staff_search).",
            )
        })?;

    // Open StaffSearchReport if not already open.
    if !panel_open(STAFF_SEARCH_REPORT)? {
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(STAFF_SEARCH_REPORT, RECRUITMENT_SCREEN)?;
        pause();
        // If an overlay like NonPlayerReport sits over RecruitmentScreen, step back once.
        if panel_open(NON_PLAYER_REPORT)? {
            if let Some(back) = shown(json!({ "name": "BackButton", "limit": 5 }))?
                .into_iter()
                .next()
            {
                press(&back)?;
                pause();
            }
        }
        if !panel_open(STAFF_SEARCH_REPORT)?
            && !open_by_event(RECRUITMENT_SCREEN, STAFF_SEARCH_REPORT)?
        {
            let sub_menu = staff_recruitment_menu(STAFF_SEARCH_REPORT)?;
            let db_entry = dropdown_rows_under(&sub_menu)?
                .into_iter()
                .find(|(label, _, _)| matches_any_label(label, &STAFF_DB_LABELS))
                .map(|(_, el, _)| el)
                .ok_or_else(|| {
                    not_confirmed(
                        STAFF_SEARCH_REPORT,
                        "Staff Database entry not found under Staff Recruitment submenu",
                    )
                })?;
            press(&db_entry)?;
            wait_for_panel(STAFF_SEARCH_REPORT, STAFF_SEARCH_REPORT)?;
            pause();
        }
    }

    let root = find(json!({ "name": STAFF_SEARCH_REPORT, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(STAFF_SEARCH_REPORT, "StaffSearchReport not found"))?;

    let find_link = |query: &str| -> Result<Option<(String, Element)>, ToolError> {
        let texts = shown(json!({ "name": "primary-text", "under": root, "limit": 150 }))?;
        let mut best: Option<(u8, String, Element)> = None;
        for el in texts {
            if !el.text.as_deref().is_some_and(|t| t.contains("link=\"0\"")) {
                continue;
            }
            let Some(name) = plain(&el) else {
                continue;
            };
            if let Some(score) = match_label_score(&name, query) {
                if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                    best = Some((score, name, el));
                }
            }
        }
        Ok(best.map(|(_, n, el)| (n, el)))
    };

    let found = if let Some(hit) = find_link(staff)? {
        hit
    } else {
        crate::game::recruitment::apply_name_search(staff)?;
        pause();
        find_link(staff)?.ok_or_else(|| {
            ToolError::invalid(
                format!("no staff member matching {staff:?} found in StaffSearchReport"),
                "Check the spelling via save_staff_search (only staff within club scouting range appear).",
            )
        })?
    };

    let (matched_name, link_el) = found;
    bridge::ui_follow_link(&link_el.path, None, 0)?;
    wait_for_panel(NON_PLAYER_REPORT, NON_PLAYER_REPORT)?;
    pause();

    // Open Contrato dropdown and press "Abordar Para Assinar" / "Approach to Sign".
    let contract_tab = wait_for(NON_PLAYER_REPORT, "Contrato tab on NonPlayerReport", || {
        Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
            .into_iter()
            .find(|el| {
                el.under(SECONDARY_TABS)
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, &CONTRACT_TAB_LABELS))
            }))
    })?;
    press(&contract_tab)?;
    let menu = wait_for(NON_PLAYER_REPORT, "Contrato dropdown opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    })?;
    let rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
    // Prefer the bound `FMSubtabActionEntry` action id via `ui_bindings(subtabs: true)` so
    // "Approach To Sign" / "Offer Contract" is located independently of client language (#93),
    // falling back to label matching on older bridges.
    let bound_label = match crate::game::ui::subtab_action_label("PersonApproachToSign")? {
        Some(label) => Some(label),
        None => crate::game::ui::subtab_action_label("PersonOfferContract")?,
    };
    let Some((matched_entry, entry_el, _)) = rows.into_iter().find(|(label, _, _)| {
        bound_label
            .as_deref()
            .is_some_and(|want| label.eq_ignore_ascii_case(want))
            || (bound_label.is_none() && matches_any_label(label, &APPROACH_SIGN_LABELS))
    }) else {
        return Err(not_confirmed(
            NON_PLAYER_REPORT,
            format!("Contrato menu for {matched_name} has no Approach to Sign entry"),
        ));
    };
    press(&entry_el)?;
    wait_for_panel("ContractNegotiationTool", "ContractNegotiationTool")?;
    pause();

    // Forward optional action/wage to game_contract_negotiate so the caller can read or sign in
    // one call.
    let mut neg_args = json!({});
    if let Some(a) = arguments.get("action") {
        neg_args["action"] = a.clone();
    }
    if let Some(w) = arguments.get("wage") {
        neg_args["wage"] = w.clone();
    }
    let mut reply = crate::game::recruitment::contract_negotiate(&neg_args)?;
    reply["staff"] = json!(matched_name);
    reply["opened_entry"] = json!(matched_entry);
    Ok(reply)
}

const CLUB_FACILITIES_CARD: &str = "ClubFacilitiesCard";
const CLUB_AFFILIATES_CARD: &str = "ClubAffiliatesCard";
const CLUB_PROFILE_LABELS: [&str; 2] = ["perfil do clube", "club info"];
const FACILITIES_LABELS: [&str; 2] = ["infra-estruturas", "facilities"];
const AFFILIATES_LABELS: [&str; 2] = ["clubes parceiros", "affiliates"];

fn open_club_profile_card(target_panel: &str, entry_labels: &[&str]) -> Result<String, ToolError> {
    if !panel_open(target_panel)? && !open_by_event(CLUB_SCREEN, target_panel)? {
        bridge::open_tab(Some(CLUB_SCREEN))?;
        wait_for_panel(target_panel, CLUB_SCREEN)?;
        pause();
        let profile_tab = wait_for(target_panel, "Perfil do clube tab on ClubScreen", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &CLUB_PROFILE_LABELS))
                }))
        })?;
        press(&profile_tab)?;
        let entry = wait_for(target_panel, "Club profile menu entry showing", || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            Ok(shown(
                json!({ "type": "SIText", "under": format!("{}/0", menu.path), "limit": 30 }),
            )?
            .into_iter()
            .find(|el| {
                el.name.as_deref() == Some("NavEntry")
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, entry_labels))
            }))
        })?;
        press(&entry)?;
        wait_for_panel(target_panel, target_panel)?;
        pause();
    }
    find(json!({ "name": target_panel, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(target_panel, format!("{target_panel} not found")))
}

/// The `game_club_facilities_read` tool: open `ClubFacilitiesCard` (`Infra-estruturas`) and
/// `ClubAffiliatesCard` (`Clubes Parceiros`) from `ClubScreen` -> `Perfil do clube` and read
/// stadium, training, youth facilities and affiliated clubs live.
pub fn club_facilities_read(_arguments: &Value) -> ToolResult {
    let fac_root = open_club_profile_card(CLUB_FACILITIES_CARD, &FACILITIES_LABELS)?;
    let fac_texts = shown(json!({ "type": "SIText", "under": fac_root, "limit": 160 }))?;
    let mut facilities: Vec<Value> = Vec::new();
    let mut ratings: Vec<String> = Vec::new();
    let mut pending_key: Option<String> = None;

    for el in fac_texts {
        let Some(text) = plain(&el) else {
            continue;
        };
        if el.name.as_deref() == Some("description") {
            ratings.push(text.clone());
            if let Some(k) = pending_key.take() {
                facilities.push(json!({ "field": k, "value": text }));
            }
        } else if el.under("left-side") || el.under("let-side") {
            pending_key = Some(text);
        } else if el.under("right-side") {
            if let Some(k) = pending_key.take() {
                facilities.push(json!({ "field": k, "value": text }));
            }
        }
    }

    let aff_root = open_club_profile_card(CLUB_AFFILIATES_CARD, &AFFILIATES_LABELS)?;
    let aff_texts = shown(json!({ "type": "SIText", "under": aff_root, "limit": 120 }))?;
    let mut affiliates: Vec<Value> = Vec::new();
    let mut cur_name: Option<String> = None;
    let mut cur_nation: Option<String> = None;
    let mut cur_div: Option<String> = None;

    for el in aff_texts {
        if !el.under("button-affiliated-club") {
            continue;
        }
        let Some(text) = plain(&el) else {
            continue;
        };
        match el.name.as_deref() {
            Some("primary-text") => {
                if let Some(name) = cur_name.take() {
                    affiliates.push(json!({
                        "club": name,
                        "nation": cur_nation.take(),
                        "division": cur_div.take(),
                        "link": null,
                    }));
                }
                cur_name = Some(text);
            }
            Some("NationName") => cur_nation = Some(text),
            Some("DivisionName") => cur_div = Some(text),
            Some("text") => {
                if let Some(name) = cur_name.take() {
                    affiliates.push(json!({
                        "club": name,
                        "nation": cur_nation.take(),
                        "division": cur_div.take(),
                        "link": text,
                    }));
                }
            }
            _ => {}
        }
    }
    if let Some(name) = cur_name.take() {
        affiliates.push(json!({
            "club": name,
            "nation": cur_nation.take(),
            "division": cur_div.take(),
            "link": null,
        }));
    }

    Ok(json!({
        "ratings": ratings,
        "facilities_count": facilities.len(),
        "facilities": facilities,
        "affiliates_count": affiliates.len(),
        "affiliates": affiliates,
    }))
}

const DEVELOPMENT_LABELS: [&str; 2] = ["desenvolvimento", "development"];

/// The `game_squad_move_player` tool: open a player from the first team (`team` omitted) or a
/// youth/reserve squad tab (`team`, e.g. `"Houston 2"`, `"Dynamo Academy"`), open their
/// `Desenvolvimento` dropdown, expand squad/affiliate `ChildDropdown` submenus, and either list
/// available move/availability actions (when `action` is omitted) or execute `action`.
pub fn squad_move_player(arguments: &Value) -> ToolResult {
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player is required",
                "Pass the player's name (for example from save_squad_list or save_youth_and_loans_list).",
            )
        })?;
    let team = arguments
        .get("team")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let matched_player = if let Some(team_q) = team {
        bridge::open_tab(Some(SQUAD_SCREEN))?;
        wait_for_panel("TeamSquadReport", SQUAD_SCREEN)?;
        pause();
        let tab = wait_for(
            "TeamSquadReport",
            "youth/reserve team tab on SquadScreen",
            || {
                let q = team_q.to_lowercase();
                Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                    .into_iter()
                    .find(|el| {
                        el.under(SECONDARY_TABS)
                            && plain(el)
                                .as_deref()
                                .is_some_and(|s| s.to_lowercase().contains(&q))
                    }))
            },
        )?;
        press(&tab)?;
        let entry = wait_for("TeamSquadReport", "reserve squad menu opening", || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            Ok(shown(
                json!({ "type": "SIText", "under": format!("{}/0", menu.path), "limit": 20 }),
            )?
            .into_iter()
            .find(|el| el.name.as_deref() == Some("NavEntry")))
        })?;
        press(&entry)?;
        wait_for_panel("TeamSquadReport", "TeamSquadReport")?;
        pause();
        let root = find(json!({ "name": "TeamSquadReport", "limit": 3 }))?
            .into_iter()
            .next()
            .map(|el| el.path)
            .ok_or_else(|| not_confirmed("TeamSquadReport", "TeamSquadReport not found"))?;
        let (name, link_el) = wait_for("TeamSquadReport", "player link in reserve squad", || {
            let texts = shown(json!({ "name": "primary-text", "under": root, "limit": 200 }))?;
            let mut best: Option<(u8, String, Element)> = None;
            for el in texts {
                if !el.text.as_deref().is_some_and(|t| t.contains("link=\"0\"")) {
                    continue;
                }
                let Some(n) = plain(&el) else {
                    continue;
                };
                if let Some(score) = match_label_score(&n, player) {
                    if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best = Some((score, n, el));
                    }
                }
            }
            Ok(best.map(|(_, n, el)| (n, el)))
        })?;
        bridge::ui_follow_link(&link_el.path, None, 0)?;
        wait_for_panel(PLAYER_REPORT, PLAYER_REPORT)?;
        pause();
        name
    } else {
        open_squad_player_report(player)?
    };

    let dev_tab = wait_for(PLAYER_REPORT, "Desenvolvimento tab on PlayerReport", || {
        Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
            .into_iter()
            .find(|el| {
                el.under(SECONDARY_TABS)
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, &DEVELOPMENT_LABELS))
            }))
    })?;
    let open_dev_menu = || -> Result<Element, ToolError> {
        press(&dev_tab)?;
        wait_for(PLAYER_REPORT, "Desenvolvimento dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })
    };

    let open_dev_submenu = |cat_label: &str| -> Result<String, ToolError> {
        // Ensure the top-level menu is open, then press the category's ChildDropdown.
        // If pressing it dismissed a previous submenu (closing FloatingElement to 0 children),
        // reopen Desenvolvimento once and press the category's ChildDropdown again.
        for _ in 0..2 {
            let cur_menu = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0);
            let active_menu = match cur_menu {
                Some(m) => m,
                None => open_dev_menu()?,
            };
            let fresh_dd = dropdown_rows_under(&format!("{}/0", active_menu.path))?
                .into_iter()
                .find(|(lbl, _, _)| lbl == cat_label)
                .and_then(|(_, _, dd)| dd)
                .ok_or_else(|| {
                    not_confirmed(PLAYER_REPORT, format!("submenu {cat_label} disappeared"))
                })?;
            press(&fresh_dd)?;
            if let Some(m) = poll_for(MENU_TRIES, || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children >= 2))
            })? {
                return Ok(format!("{}/{}", m.path, m.children - 1));
            }
        }
        Err(not_confirmed(
            PLAYER_REPORT,
            format!("Desenvolvimento submenu {cat_label} did not open"),
        ))
    };

    let menu = open_dev_menu()?;
    let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;

    let mut actions_out: Vec<Value> = Vec::new();
    let mut best_match: Option<(u8, Option<String>, String)> = None;

    for (top_label, top_el, child_dd) in top_rows {
        if child_dd.is_some() {
            let sub_menu = open_dev_submenu(&top_label)?;
            for (sub_label, _, _) in dropdown_rows_under(&sub_menu)? {
                actions_out.push(json!({
                    "category": top_label,
                    "action": sub_label,
                }));
                if let Some(q) = want_action {
                    if let Some(score) = match_label_score(&sub_label, q) {
                        if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                            best_match = Some((score, Some(top_label.clone()), sub_label));
                        }
                    }
                }
            }
        } else if top_el.name.as_deref() != Some("NavEntry") {
            actions_out.push(json!({
                "category": null,
                "action": top_label,
            }));
            if let Some(q) = want_action {
                if let Some(score) = match_label_score(&top_label, q) {
                    if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best_match = Some((score, None, top_label));
                    }
                }
            }
        }
    }

    let Some(want) = want_action else {
        return Ok(json!({
            "executed": false,
            "player": matched_player,
            "team": team,
            "count": actions_out.len(),
            "actions": actions_out,
            "note": "Pass `action` to execute one of these squad/reserve/affiliate move actions.",
        }));
    };

    let Some((_, m_cat, m_act)) = best_match else {
        return Err(ToolError::invalid(
            format!("no squad move action matching {want:?} for {matched_player}"),
            format!(
                "Available actions: {}",
                actions_out
                    .iter()
                    .filter_map(|v| v["action"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    };

    let target_el = if let Some(ref cat) = m_cat {
        let sub_menu = open_dev_submenu(cat)?;
        dropdown_rows_under(&sub_menu)?
            .into_iter()
            .find(|(label, _, _)| label == &m_act)
            .map(|(_, el, _)| el)
            .ok_or_else(|| not_confirmed(PLAYER_REPORT, format!("action {m_act} disappeared")))?
    } else {
        let active_menu = match find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        {
            Some(m) => m,
            None => open_dev_menu()?,
        };
        dropdown_rows_under(&format!("{}/0", active_menu.path))?
            .into_iter()
            .find(|(label, _, _)| label == &m_act)
            .map(|(_, el, _)| el)
            .ok_or_else(|| not_confirmed(PLAYER_REPORT, format!("action {m_act} disappeared")))?
    };

    press(&target_el)?;
    let (dialog_title, dialog_message, dialog_confirmed) = wait_for_modal_and_handle(true)?;

    Ok(json!({
        "executed": true,
        "player": matched_player,
        "team": team,
        "category": m_cat,
        "action": m_act,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_confirmed": dialog_confirmed,
    }))
}

const CAPTAINS_CARD: &str = "SquadCaptainsCard";
const MEDICAL_REPORT: &str = "MedicalCentreCurrentInjuriesReport";
const COMPETITION_SITE: &str = "CompetitionSite";
const PORTAL_SCREEN: &str = "PortalScreen";
const FIRST_TEAM_TAB_LABELS: [&str; 2] = ["Equipa Principal", "First Team"];
const CAPTAINS_LABELS: [&str; 2] = ["Capitães", "Captains"];
const MEDICAL_LABELS: [&str; 2] = ["Departamento Médico", "Medical Centre"];
const COMPETITIONS_TAB_LABELS: [&str; 2] = ["Competições", "Competitions"];

fn open_squad_first_team_entry(
    entry_labels: &[&str],
    target_panel: &str,
) -> Result<String, ToolError> {
    if !panel_open(target_panel)? && !open_by_event(SQUAD_SCREEN, target_panel)? {
        bridge::open_tab(Some(SQUAD_SCREEN))?;
        wait_for_panel(SQUAD_SCREEN, SQUAD_SCREEN)?;
        let tab = wait_for(SQUAD_SCREEN, "Equipa Principal tab on SquadScreen", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &FIRST_TEAM_TAB_LABELS))
                }))
        })?;
        press(&tab)?;
        let menu = wait_for(SQUAD_SCREEN, "Equipa Principal dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let item = shown(json!({ "type": "SIText", "under": menu.path, "limit": 30 }))?
            .into_iter()
            .find(|el| {
                plain(el)
                    .as_deref()
                    .is_some_and(|s| matches_any_label(s, entry_labels))
            })
            .ok_or_else(|| {
                not_confirmed(
                    SQUAD_SCREEN,
                    format!("entry {entry_labels:?} not found in Equipa Principal dropdown"),
                )
            })?;
        press(&item)?;
        wait_for_panel(target_panel, target_panel)?;
        pause();
    }
    let root = wait_for(target_panel, &format!("{target_panel} showing"), || {
        Ok(find(json!({ "name": target_panel, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(target_panel)))
    })?;
    Ok(root.path)
}

fn read_captains_rhs(card_path: &str) -> Result<(Option<String>, Option<String>), ToolError> {
    let rhs = find(json!({ "name": "RHSPanel", "under": card_path, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown);
    let under = rhs.as_ref().map(|e| e.path.as_str()).unwrap_or(card_path);
    let texts = shown(json!({ "type": "SIText", "under": under, "limit": 40 }))?;
    let mut captain = None;
    let mut vice = None;
    for (i, el) in texts.iter().enumerate() {
        match el.name.as_deref() {
            Some("CaptainText") => {
                captain = texts[i + 1..]
                    .iter()
                    .find(|t| t.name.as_deref() == Some("primary-text"))
                    .and_then(plain);
            }
            Some("ViceCaptainText") => {
                vice = texts[i + 1..]
                    .iter()
                    .find(|t| t.name.as_deref() == Some("primary-text"))
                    .and_then(plain);
            }
            _ => {}
        }
    }
    Ok((captain, vice))
}

/// The `game_captains_manage` tool: open `SquadCaptainsCard` (`SquadScreen` -> `Equipa Principal`
/// -> `Capitães`), read current captain, vice-captain and top leadership candidates, and
/// optionally change `captain`, `vice_captain`, or quick-pick stand-in captains.
pub fn captains_manage(arguments: &Value) -> ToolResult {
    let want_captain = arguments
        .get("captain")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_vice = arguments
        .get("vice_captain")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let quick_pick = arguments
        .get("quick_pick_standins")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let card_path = open_squad_first_team_entry(&CAPTAINS_LABELS, CAPTAINS_CARD)?;
    let (before_captain, before_vice) = read_captains_rhs(&card_path)?;

    let mut changed = false;
    let mut changes: Vec<Value> = Vec::new();

    for (role_name, want_player, trigger_button) in [
        ("captain", want_captain, "ChangeCaptain"),
        ("vice_captain", want_vice, "ChangeViceCaptain"),
    ] {
        let Some(target_name) = want_player else {
            continue;
        };
        let rhs = find(json!({ "name": "RHSPanel", "under": card_path, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown);
        let under = rhs.as_ref().map(|e| e.path.as_str()).unwrap_or(&card_path);
        let trigger = shown(json!({ "type": "SIText", "under": under, "limit": 40 }))?
            .into_iter()
            .find(|el| el.under(trigger_button) && plain(el).is_some())
            .ok_or_else(|| {
                not_confirmed(
                    CAPTAINS_CARD,
                    format!("no dropdown trigger for {role_name}"),
                )
            })?;
        press(&trigger)?;
        let menu = wait_for(CAPTAINS_CARD, "captain picker dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let options = shown(json!({ "type": "SIText", "under": menu.path, "limit": 80 }))?;
        let mut best: Option<(u8, String, Element)> = None;
        for el in options {
            let Some(label) = plain(&el) else {
                continue;
            };
            if let Some(score) = match_label_score(&label, target_name) {
                if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                    best = Some((score, label, el));
                }
            }
        }
        let Some((_, matched, el)) = best else {
            return Err(ToolError::invalid(
                format!("no player matching {target_name:?} in {role_name} dropdown"),
                "Pass a player name from the first-team squad.",
            ));
        };
        press(&el)?;
        let _ = wait_for_modal_and_handle(true)?;
        pause();
        changed = true;
        changes.push(json!({ "role": role_name, "selected": matched }));
    }

    if quick_pick {
        if let Some(qp) =
            find(json!({ "name": "QuickPickButton", "under": card_path, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.enabled)
        {
            press(&qp)?;
            pause();
            changed = true;
            changes.push(json!({ "role": "stand_ins", "action": "quick_pick" }));
        }
    }

    let (captain, vice_captain) = read_captains_rhs(&card_path)?;

    // Read top candidates (player, age, leadership, teamwork) from the left table.
    let texts = shown(json!({ "type": "SIText", "under": card_path, "limit": 120 }))?;
    let mut candidates: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        if texts[i].name.as_deref() == Some("primary-text") && texts[i].under("PlayerNameFrame") {
            let name = plain(&texts[i]).unwrap_or_default();
            let mut age = None;
            let mut badges: Vec<String> = Vec::new();
            let mut j = i + 1;
            while j < texts.len() && j <= i + 6 {
                if texts[j].name.as_deref() == Some("primary-text")
                    && texts[j].under("PlayerNameFrame")
                {
                    break;
                }
                match texts[j].name.as_deref() {
                    Some("Value") if age.is_none() => age = plain(&texts[j]),
                    Some("badge-text") => {
                        if let Some(b) = plain(&texts[j]) {
                            badges.push(b);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            candidates.push(json!({
                "player": name,
                "age": age,
                "leadership": badges.first(),
                "teamwork": badges.get(1),
            }));
        }
        i += 1;
    }

    Ok(json!({
        "captain": captain,
        "vice_captain": vice_captain,
        "before": {
            "captain": before_captain,
            "vice_captain": before_vice,
        },
        "changed": changed,
        "changes": changes,
        "candidates_count": candidates.len(),
        "candidates": candidates,
    }))
}

/// The `game_medical_read` tool: open `MedicalCentreCurrentInjuriesReport` (`SquadScreen` ->
/// `Equipa Principal` -> `Departamento Médico`) and read current injuries, injury risk list,
/// players under monitoring, and season injury summary.
pub fn medical_read(_arguments: &Value) -> ToolResult {
    let report_path = open_squad_first_team_entry(&MEDICAL_LABELS, MEDICAL_REPORT)?;
    let texts = shown(json!({ "type": "SIText", "under": report_path, "limit": 160 }))?;

    let mut injuries: Vec<Value> = Vec::new();
    let mut risk_summary: Option<String> = None;
    let mut risk_detail: Option<String> = None;
    let mut at_risk: Vec<String> = Vec::new();
    let mut monitoring_summary: Option<String> = None;
    let mut monitoring: Vec<String> = Vec::new();
    let mut season_injuries: Option<String> = None;
    let mut expected_diff: Option<String> = None;

    let mut section = "injuries";
    let mut i = 0;
    while i < texts.len() {
        let el = &texts[i];
        let Some(txt) = plain(el) else {
            i += 1;
            continue;
        };
        if contains_label(&txt, &["em risco", "at risk"]) {
            risk_summary = Some(txt);
            section = "risk";
            i += 1;
            continue;
        }
        if el.name.as_deref() == Some("monitoring-text")
            || contains_label(&txt, &["monitorização", "monitoring"])
        {
            monitoring_summary = Some(txt);
            section = "monitoring";
            i += 1;
            continue;
        }
        if contains_label(&txt, &["lesões desde", "injuries since"]) {
            season_injuries = Some(txt);
            section = "season";
            i += 1;
            continue;
        }
        if el.name.as_deref() == Some("SeasonInjurySummaryDataText") {
            expected_diff = Some(txt);
            i += 1;
            continue;
        }

        match section {
            "injuries" => {
                if el.name.as_deref() == Some("primary-text")
                    && el.under("player-name-button-template")
                {
                    let mut fields: Vec<String> = Vec::new();
                    let mut j = i + 1;
                    while j < texts.len() && j <= i + 7 {
                        let next = &texts[j];
                        let Some(nt) = plain(next) else {
                            j += 1;
                            continue;
                        };
                        if (next.name.as_deref() == Some("primary-text")
                            && next.under("player-name-button-template"))
                            || contains_label(&nt, &["em risco", "at risk"])
                        {
                            break;
                        }
                        fields.push(nt);
                        j += 1;
                    }
                    injuries.push(json!({
                        "player": txt,
                        "playing_time": fields.first(),
                        "injury": fields.get(1),
                        "duration": fields.get(2),
                        "severity": fields.get(3),
                        "treatment": fields.get(4),
                        "returns_in": fields.get(5),
                    }));
                    i = j;
                    continue;
                }
            }
            "risk" => {
                if el.name.as_deref() == Some("title-text") {
                    section = "post_risk";
                } else if el.name.as_deref() == Some("primary-text") {
                    at_risk.push(txt);
                } else if contains_label(&txt, &["exausto", "jaded", "recorrente", "recurring"]) {
                    risk_detail = Some(txt);
                }
            }
            "monitoring" => {
                if el.name.as_deref() == Some("title-text") {
                    section = "post_monitoring";
                } else if el.text.as_deref().is_some_and(|raw| raw.contains("<link=")) {
                    monitoring.push(txt);
                }
            }
            _ => {}
        }
        i += 1;
    }

    Ok(json!({
        "injuries_count": injuries.len(),
        "injuries": injuries,
        "risk": {
            "summary": risk_summary,
            "detail": risk_detail,
            "players": at_risk,
        },
        "monitoring": {
            "summary": monitoring_summary,
            "players": monitoring,
        },
        "season_summary": {
            "injuries": season_injuries,
            "expected_diff": expected_diff,
        },
    }))
}

fn is_standings_header(el: &Element) -> bool {
    el.under("column-headers") || el.classes.iter().any(|c| c == "table-header-xs")
}

fn path_segment_usize(path: &str, depth: usize) -> Option<usize> {
    path.split('/').nth(depth)?.parse::<usize>().ok()
}

fn is_signed_int(text: &str) -> bool {
    let s = text.trim();
    let digits = s
        .strip_prefix('+')
        .or_else(|| s.strip_prefix('-'))
        .or_else(|| s.strip_prefix('−'))
        .unwrap_or(s);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// Map a standings row's stat cells (ordered left-to-right after the team column) to semantic
/// fields using the aligned column headers when available and the standard FM league-table
/// layouts otherwise (8 numeric stat columns: Pld, W, D, L, For, Ag, GD, Pts; 3 numeric stat
/// columns: Pld, GD, Pts).
fn build_standings_row(pos: String, team: String, cells: &[(Option<&str>, String)]) -> Value {
    let numeric: Vec<(Option<&str>, &str)> = cells
        .iter()
        .filter(|(_, val)| is_signed_int(val))
        .map(|(hdr, val)| (*hdr, val.as_str()))
        .collect();

    let mut played: Option<&str> = None;
    let mut won: Option<&str> = None;
    let mut drawn: Option<&str> = None;
    let mut lost: Option<&str> = None;
    let mut goals_for: Option<&str> = None;
    let mut goals_against: Option<&str> = None;
    let mut goal_difference: Option<&str> = None;
    let mut points: Option<&str> = None;

    if numeric.len() == 8 {
        played = Some(numeric[0].1);
        won = Some(numeric[1].1);
        drawn = Some(numeric[2].1);
        lost = Some(numeric[3].1);
        goals_for = Some(numeric[4].1);
        goals_against = Some(numeric[5].1);
        goal_difference = Some(numeric[6].1);
        points = Some(numeric[7].1);
    } else if numeric.len() == 3 {
        played = Some(numeric[0].1);
        goal_difference = Some(numeric[1].1);
        points = Some(numeric[2].1);
    } else {
        // Match by column header label when a custom or non-standard column count is shown.
        let hdrs_lower: Vec<String> = numeric
            .iter()
            .filter_map(|(h, _)| h.map(|s| s.trim().to_lowercase()))
            .collect();
        let has_w = hdrs_lower.iter().any(|h| h == "w");
        let has_e = hdrs_lower.iter().any(|h| h == "e");
        for (hdr, val) in &numeric {
            let Some(h) = hdr.map(|s| s.trim().to_lowercase()) else {
                continue;
            };
            match h.as_str() {
                "pld" | "pl" | "j" | "pj" | "sp" if played.is_none() => played = Some(val),
                "w" | "v" if won.is_none() => won = Some(val),
                "d" if has_w && drawn.is_none() => drawn = Some(val),
                "e" | "u" if drawn.is_none() => drawn = Some(val),
                "l" if lost.is_none() => lost = Some(val),
                "d" if has_e && lost.is_none() => lost = Some(val),
                "for" | "f" | "gf" | "gm" | "bp" if goals_for.is_none() => goals_for = Some(val),
                "ag" | "a" | "ga" | "gs" | "bc" if goals_against.is_none() => {
                    goals_against = Some(val);
                }
                "gd" | "dg" | "dif" | "diff" | "+/-" if goal_difference.is_none() => {
                    goal_difference = Some(val);
                }
                "pts" | "pt" | "pkt" if points.is_none() => points = Some(val),
                _ => {}
            }
        }
        if played.is_none() {
            played = numeric.first().map(|(_, v)| *v);
        }
        if points.is_none() && numeric.len() >= 2 {
            points = numeric.last().map(|(_, v)| *v);
        }
        if goal_difference.is_none() && numeric.len() >= 3 {
            goal_difference = numeric.get(numeric.len() - 2).map(|(_, v)| *v);
        }
    }

    let mut row = serde_json::Map::new();
    row.insert("position".into(), json!(pos));
    row.insert("team".into(), json!(team));
    row.insert("played".into(), json!(played));
    if let Some(v) = won {
        row.insert("won".into(), json!(v));
    }
    if let Some(v) = drawn {
        row.insert("drawn".into(), json!(v));
    }
    if let Some(v) = lost {
        row.insert("lost".into(), json!(v));
    }
    if let Some(v) = goals_for {
        row.insert("goals_for".into(), json!(v));
    }
    if let Some(v) = goals_against {
        row.insert("goals_against".into(), json!(v));
    }
    row.insert("goal_difference".into(), json!(goal_difference));
    row.insert("points".into(), json!(points));
    Value::Object(row)
}

/// Parse one viewport snapshot of `SIText` elements under `LeagueTable` into `(group, columns,
/// rows)` sections. Cells within each row are grouped by their shared row container (common path
/// prefix of `Position` and `ClubLink`) and aligned to `column-headers` by column slot index.
pub(crate) fn parse_standings_tables(
    texts: &[Element],
) -> Vec<(Option<String>, Vec<String>, Vec<Value>)> {
    let mut sections: Vec<(Option<String>, Vec<String>, Vec<Value>)> = Vec::new();
    let mut current_group: Option<String> = None;
    let mut current_headers: Vec<(usize, String)> = Vec::new();
    let mut header_els: Vec<&Element> = Vec::new();
    let mut saw_row_since_header = false;
    let mut current_rows: Vec<Value> = Vec::new();

    let finalize_headers = |els: &[&Element]| -> Vec<(usize, String)> {
        if els.len() >= 2 {
            let depth = shared_segments(&els[0].path, &els[1].path);
            let mut mapped: Vec<(usize, String)> = Vec::new();
            for (fallback_idx, el) in els.iter().enumerate() {
                let Some(label) = plain(el) else {
                    continue;
                };
                let col_idx = path_segment_usize(&el.path, depth).unwrap_or(fallback_idx);
                mapped.push((col_idx, label));
            }
            mapped
        } else {
            els.iter()
                .enumerate()
                .filter_map(|(i, el)| Some((i, plain(el)?)))
                .collect()
        }
    };

    let mut i = 0;
    while i < texts.len() {
        let el = &texts[i];
        if el.name.as_deref() == Some("GroupNameLabel") {
            if !current_rows.is_empty() {
                let cols: Vec<String> = current_headers.iter().map(|(_, s)| s.clone()).collect();
                sections.push((
                    current_group.take(),
                    cols,
                    std::mem::take(&mut current_rows),
                ));
            }
            current_group = plain(el);
            i += 1;
            continue;
        }
        if is_standings_header(el) {
            if saw_row_since_header {
                header_els.clear();
                saw_row_since_header = false;
            }
            header_els.push(el);
            current_headers = finalize_headers(&header_els);
            i += 1;
            continue;
        }
        if el.name.as_deref() == Some("Position") {
            let pos = plain(el).unwrap_or_default();
            if let Some(team_el) = texts.get(i + 1)
                && team_el.name.as_deref() == Some("primary-text")
                && team_el.under("ClubLink")
            {
                saw_row_since_header = true;
                let team = plain(team_el).unwrap_or_default();
                let row_depth = shared_segments(&el.path, &team_el.path);
                let pos_slot = path_segment_usize(&el.path, row_depth);
                let team_slot = path_segment_usize(&team_el.path, row_depth);
                let first_hdr_slot = current_headers.first().map(|(c, _)| *c).unwrap_or(0);

                let mut raw_cells: Vec<(Option<usize>, String)> = Vec::new();
                let mut j = i + 2;
                while j < texts.len() {
                    let cell = &texts[j];
                    if cell.name.as_deref() == Some("Position")
                        || cell.name.as_deref() == Some("GroupNameLabel")
                        || is_standings_header(cell)
                    {
                        break;
                    }
                    // Stop once we leave this row container (when paths carry a shared row prefix).
                    if row_depth > 0 && shared_segments(&el.path, &cell.path) < row_depth {
                        break;
                    }
                    let slot = path_segment_usize(&cell.path, row_depth);
                    if let (Some(ts), Some(cs)) = (team_slot, slot)
                        && cs <= ts
                    {
                        j += 1;
                        continue;
                    }
                    if let Some(val) = plain(cell) {
                        // Keep the first text per column slot so nested sub-labels don't duplicate.
                        if slot.is_none() || !raw_cells.iter().any(|(s, _)| *s == slot) {
                            raw_cells.push((slot, val));
                        }
                    }
                    j += 1;
                }

                let aligned: Vec<(Option<&str>, String)> = raw_cells
                    .into_iter()
                    .enumerate()
                    .map(|(offset, (slot, val))| {
                        let hdr = match (pos_slot, slot) {
                            (Some(ps), Some(cs)) if cs >= ps => {
                                let target = (cs - ps) + first_hdr_slot;
                                current_headers
                                    .iter()
                                    .find(|(c, _)| *c == target)
                                    .map(|(_, s)| s.as_str())
                            }
                            _ => current_headers.get(2 + offset).map(|(_, s)| s.as_str()),
                        };
                        (hdr, val)
                    })
                    .collect();

                current_rows.push(build_standings_row(pos, team, &aligned));
                i = j;
                continue;
            }
        }
        i += 1;
    }
    if !current_rows.is_empty() {
        let cols: Vec<String> = current_headers.iter().map(|(_, s)| s.clone()).collect();
        sections.push((current_group, cols, current_rows));
    }
    sections
}

/// The `game_standings_read` tool: open `CompetitionSite` (`PortalScreen` -> `Competições` ->
/// matching `competition` or the first league competition) and read all league tables (`LeagueTable`)
/// and recent round results.
pub fn standings_read(arguments: &Value) -> ToolResult {
    let want_comp = arguments
        .get("competition")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    bridge::open_tab(Some(PORTAL_SCREEN))?;
    wait_for_panel(PORTAL_SCREEN, PORTAL_SCREEN)?;

    let comp_tab = wait_for(PORTAL_SCREEN, "Competições tab on PortalScreen", || {
        Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
            .into_iter()
            .find(|el| {
                el.under(SECONDARY_TABS)
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, &COMPETITIONS_TAB_LABELS))
            }))
    })?;
    press(&comp_tab)?;
    let menu = wait_for(PORTAL_SCREEN, "Competições dropdown opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    })?;

    let comp_entries: Vec<(String, Element)> =
        shown(json!({ "type": "SIText", "under": menu.path, "limit": 25 }))?
            .into_iter()
            .filter_map(|el| {
                let s = plain(&el)?;
                if is_label(&s, &["Visão Geral", "Overview"]) {
                    return None;
                }
                Some((s, el))
            })
            .collect();

    let (comp_name, comp_el) = if let Some(q) = want_comp {
        let mut best: Option<(u8, String, Element)> = None;
        for (name, el) in &comp_entries {
            if let Some(score) = match_label_score(name, q) {
                if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                    best = Some((score, name.clone(), el.clone()));
                }
            }
        }
        best.map(|(_, n, e)| (n, e)).ok_or_else(|| {
            ToolError::invalid(
                format!("no competition matching {q:?}"),
                format!(
                    "Available competitions: {}",
                    comp_entries
                        .iter()
                        .map(|(n, _)| n.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        })?
    } else {
        comp_entries.into_iter().next().ok_or_else(|| {
            not_confirmed(PORTAL_SCREEN, "no competitions listed under Competições")
        })?
    };

    press(&comp_el)?;
    wait_for_panel(COMPETITION_SITE, COMPETITION_SITE)?;
    pause();

    let site = wait_for(COMPETITION_SITE, "CompetitionSite showing", || {
        Ok(find(json!({ "name": COMPETITION_SITE, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(COMPETITION_SITE)))
    })?;

    let table_root = find(json!({ "name": "LeagueTable", "under": site.path, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown);

    let mut merged: Vec<(Option<String>, Vec<String>, Vec<Value>)> = Vec::new();
    if let Some(tbl) = table_root {
        let mut collect_viewport = || -> Result<(), ToolError> {
            let texts = shown(json!({ "type": "SIText", "under": tbl.path, "limit": 500 }))?;
            for (group, cols, rows) in parse_standings_tables(&texts) {
                let entry = if let Some(existing) = merged.iter_mut().find(|(g, _, _)| *g == group)
                {
                    if existing.1.is_empty() && !cols.is_empty() {
                        existing.1 = cols;
                    }
                    existing
                } else {
                    merged.push((group, cols, Vec::new()));
                    merged.last_mut().unwrap()
                };
                for row in rows {
                    let team = row["team"].as_str();
                    if !entry.2.iter().any(|r| r["team"].as_str() == team) {
                        entry.2.push(row);
                    }
                }
            }
            Ok(())
        };

        let scroll = find(json!({ "type": "SIScrollView", "under": tbl.path, "limit": 6 }))?
            .into_iter()
            .find(|el| {
                el.shown
                    && el
                        .classes
                        .iter()
                        .any(|c| c == "virtualised-list__scroll-view")
            });
        if let Some(scroll) = scroll {
            scan_list(&scroll.path, LIST_STEP, LIST_VIEWS, || {
                collect_viewport()?;
                Ok(None::<()>)
            })?;
        } else {
            collect_viewport()?;
        }
    }

    let tables: Vec<Value> = merged
        .into_iter()
        .map(|(group, cols, rows)| {
            let mut obj = serde_json::Map::new();
            obj.insert("group".into(), json!(group));
            if !cols.is_empty() {
                obj.insert("columns".into(), json!(cols));
            }
            obj.insert("rows".into(), json!(rows));
            Value::Object(obj)
        })
        .collect();

    Ok(json!({
        "competition": comp_name,
        "tables_count": tables.len(),
        "tables": tables,
    }))
}

const SUPPORTERS_CARD: &str = "ClubSupportersCard";
const PROMISES_CARD: &str = "SquadPromisesCard";
const INTERNATIONALS_TOOL: &str = "SquadInternationalsTool";
const DISCIPLINE_TOOL: &str = "DisciplineTool";
const HOLIDAY_CARD: &str = "GoOnHolidayCard";

const SUPPORTERS_LABELS: [&str; 2] = ["Adeptos", "Supporters"];
const DYNAMICS_TAB_LABELS: [&str; 2] = ["Dinâmica", "Dynamics"];
const PROMISES_LABELS: [&str; 2] = ["Promessas", "Promises"];
const INTERNATIONALS_LABELS: [&str; 2] = ["Internacionais", "Internationals"];
const DISCIPLINE_LABELS: [&str; 2] = ["Disciplina", "Discipline"];
const CALENDAR_TAB_LABELS: [&str; 2] = ["Calendário", "Calendar"];
const HOLIDAY_LABELS: [&str; 2] = ["Ir de Férias", "Go on Holiday"];

/// The `game_supporters_read` tool: open `ClubSupportersCard` (`ClubScreen` -> `Adeptos`) and
/// read supporter profile breakdown, influence, season tickets, social media followers, average
/// attendance, performance feedback and supporter expectations.
pub fn supporters_read(_arguments: &Value) -> ToolResult {
    if !panel_open(SUPPORTERS_CARD)? && !open_by_event(CLUB_SCREEN, SUPPORTERS_CARD)? {
        bridge::open_tab(Some(CLUB_SCREEN))?;
        wait_for_panel(CLUB_SCREEN, CLUB_SCREEN)?;
        let tab = wait_for(CLUB_SCREEN, "Adeptos tab on ClubScreen", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &SUPPORTERS_LABELS))
                }))
        })?;
        press(&tab)?;
        wait_for_panel(SUPPORTERS_CARD, SUPPORTERS_CARD)?;
        pause();
    }
    let root = wait_for(SUPPORTERS_CARD, "ClubSupportersCard showing", || {
        Ok(find(json!({ "name": SUPPORTERS_CARD, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(SUPPORTERS_CARD)))
    })?;
    let texts = shown(json!({ "type": "SIText", "under": root.path, "limit": 120 }))?;

    let mut profile: Vec<Value> = Vec::new();
    let mut metrics: Vec<Value> = Vec::new();
    let mut summary: Option<String> = None;
    let mut expectations: Vec<Value> = Vec::new();

    let mut i = 0;
    while i < texts.len() {
        let el = &texts[i];
        let Some(txt) = plain(el) else {
            i += 1;
            continue;
        };
        match el.name.as_deref() {
            Some(n) if n.starts_with("FanPercentage") => {
                let label = texts.get(i + 1).and_then(plain);
                profile.push(json!({ "group": label, "percentage": txt }));
                i += 2;
                continue;
            }
            Some("Influence" | "TicketHolders" | "Followers" | "AvgAttendance" | "WaitingList") => {
                let val = texts.get(i + 1).and_then(plain);
                metrics.push(json!({ "field": txt, "value": val }));
                i += 2;
                continue;
            }
            Some("ColoredText") => summary = Some(txt),
            Some("name") if el.under("root") => {
                let mut importance = None;
                let mut kind = None;
                let mut reaction = None;
                let mut j = i + 1;
                while j < texts.len() && j <= i + 4 {
                    if texts[j].name.as_deref() == Some("name") && texts[j].under("root") {
                        break;
                    }
                    match texts[j].name.as_deref() {
                        Some("ImportanceText") => importance = plain(&texts[j]),
                        Some("date") => kind = plain(&texts[j]),
                        Some("text") => reaction = plain(&texts[j]),
                        _ => {}
                    }
                    j += 1;
                }
                expectations.push(json!({
                    "expectation": txt,
                    "importance": importance,
                    "type": kind,
                    "reaction": reaction,
                }));
                i = j;
                continue;
            }
            _ => {}
        }
        i += 1;
    }

    Ok(json!({
        "summary": summary,
        "profile": profile,
        "metrics": metrics,
        "expectations_count": expectations.len(),
        "expectations": expectations,
    }))
}

/// The `game_promises_read` tool: open `SquadPromisesCard` (`SquadScreen` -> `Dinâmica` ->
/// `Promessas`) and read all active manager promises.
pub fn promises_read(_arguments: &Value) -> ToolResult {
    if !panel_open(PROMISES_CARD)? && !open_by_event(SQUAD_SCREEN, PROMISES_CARD)? {
        bridge::open_tab(Some(SQUAD_SCREEN))?;
        wait_for_panel(SQUAD_SCREEN, SQUAD_SCREEN)?;
        let tab = wait_for(SQUAD_SCREEN, "Dinâmica tab on SquadScreen", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &DYNAMICS_TAB_LABELS))
                }))
        })?;
        press(&tab)?;
        let menu = wait_for(SQUAD_SCREEN, "Dinâmica dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let item = shown(json!({ "type": "SIText", "under": menu.path, "limit": 20 }))?
            .into_iter()
            .find(|el| {
                plain(el)
                    .as_deref()
                    .is_some_and(|s| matches_any_label(s, &PROMISES_LABELS))
            })
            .ok_or_else(|| not_confirmed(SQUAD_SCREEN, "Promessas entry not found in Dinâmica"))?;
        press(&item)?;
        wait_for_panel(PROMISES_CARD, PROMISES_CARD)?;
        pause();
    }
    let root = wait_for(PROMISES_CARD, "SquadPromisesCard showing", || {
        Ok(find(json!({ "name": PROMISES_CARD, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(PROMISES_CARD)))
    })?;
    let texts: Vec<String> = shown(json!({ "type": "SIText", "under": root.path, "limit": 120 }))?
        .into_iter()
        .filter_map(|el| plain(&el))
        .collect();
    let empty = texts.iter().any(|t| {
        contains_label(
            t,
            &["não tem promessas", "no active promises", "no promises"],
        )
    });
    Ok(json!({
        "empty": empty,
        "lines_count": texts.len(),
        "lines": texts,
    }))
}

/// The `game_internationals_read` tool: open `SquadInternationalsTool` (`SquadScreen` ->
/// `Equipa Principal` -> `Internacionais`) and read called-up international players with nation,
/// squad level, caps, goals, expectations and happiness.
pub fn internationals_read(_arguments: &Value) -> ToolResult {
    let root_path = open_squad_first_team_entry(&INTERNATIONALS_LABELS, INTERNATIONALS_TOOL)?;
    let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;

    let mut players: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let el = &texts[i];
        if el.name.as_deref() == Some("primary-text") && el.under("player-name-button-template") {
            let player = plain(el).unwrap_or_default();
            let mut nation = None;
            let mut rest: Vec<String> = Vec::new();
            let mut j = i + 1;
            while j < texts.len() && j <= i + 10 {
                let next = &texts[j];
                if next.name.as_deref() == Some("primary-text")
                    && next.under("player-name-button-template")
                {
                    break;
                }
                if let Some(nt) = plain(next) {
                    if next.under("NationLink") && nation.is_none() {
                        nation = Some(nt);
                    } else {
                        rest.push(nt);
                    }
                }
                j += 1;
            }
            players.push(json!({
                "player": player,
                "nation": nation,
                "squad": rest.first(),
                "caps": rest.get(1),
                "goals": rest.get(2),
                "youth_caps": rest.get(3),
                "youth_goals": rest.get(4),
                "avg_rating": rest.get(5),
                "expectations": rest.get(6),
                "happiness": rest.get(7),
            }));
            i = j;
            continue;
        }
        i += 1;
    }

    Ok(json!({
        "count": players.len(),
        "players": players,
    }))
}

/// The `game_discipline_read` tool: open `DisciplineTool` (`SquadScreen` -> `Equipa Principal`
/// -> `Disciplina`), optionally switch to `tab` (`bans`, `code_of_conduct`, or `history`), and
/// read active/potential bans or code of conduct lines.
pub fn discipline_read(arguments: &Value) -> ToolResult {
    let tab_want = arguments
        .get("tab")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("bans");

    let tab_ancestor = match tab_want.to_lowercase().as_str() {
        "bans" | "suspensões" | "suspensoes" => "BansTab",
        "code_of_conduct" | "code" | "código de conduta" | "codigo de conduta" => {
            "CodeOfConductTab"
        }
        "history" | "historial" => "HistoryTab",
        other => {
            return Err(ToolError::invalid(
                format!("unknown discipline tab {other:?}"),
                "Pass one of: bans, code_of_conduct, history.",
            ));
        }
    };

    let root_path = open_squad_first_team_entry(&DISCIPLINE_LABELS, DISCIPLINE_TOOL)?;
    let button = shown(json!({"type": "SIButton", "under": root_path, "limit": 40}))?
        .into_iter()
        .find(|element| element.under(tab_ancestor))
        .ok_or_else(|| {
            not_confirmed(DISCIPLINE_TOOL, format!("{tab_ancestor} is not available"))
        })?;
    press(&button)?;
    pause();

    let texts: Vec<String> = shown(json!({ "type": "SIText", "under": root_path, "limit": 140 }))?
        .into_iter()
        .filter(|el| {
            !el.under("BansTab") && !el.under("CodeOfConductTab") && !el.under("HistoryTab")
        })
        .filter_map(|el| plain(&el))
        .collect();

    Ok(json!({
        "tab": tab_want,
        "lines_count": texts.len(),
        "lines": texts,
    }))
}

/// The `game_holiday_go` tool: open `GoOnHolidayCard` (`PortalScreen` -> `Calendário` ->
/// `Ir de Férias`), configure `days` (1..=365), optional `use_current_tactics`,
/// `use_current_selection`, and `transfers` (`reject`/`accept_asking`/`accept_all`), and confirm
/// `Confirmar férias` (or return the dialog options without starting when `confirm: false`).
pub fn holiday_go(arguments: &Value) -> ToolResult {
    let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(1);
    let use_tactics = arguments
        .get("use_current_tactics")
        .and_then(Value::as_bool);
    let use_selection = arguments
        .get("use_current_selection")
        .and_then(Value::as_bool);
    let transfers = arguments
        .get("transfers")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let root_path =
        open_portal_secondary_entry(HOLIDAY_CARD, &CALENDAR_TAB_LABELS, &HOLIDAY_LABELS)?;

    // Select "Voltar de férias depois de: N dia(s)" (radio index 1 under ReturnRadioGroup).
    let return_radios: Vec<Element> =
        shown(json!({ "type": "SIRadioButton", "under": root_path, "limit": 10 }))?
            .into_iter()
            .filter(|el| el.under("ReturnRadioGroup"))
            .collect();
    if let Some(after_days_radio) = return_radios.get(1) {
        if after_days_radio.value.as_deref() != Some("true") {
            press(after_days_radio)?;
            pause();
        }
    }
    if let Some(int_field) =
        shown(json!({ "type": "IntegerField", "under": root_path, "limit": 5 }))?
            .into_iter()
            .find(|el| el.under("AfterDaysEnabled"))
    {
        bridge::ui_set_value(&int_field.path, json!(days))?;
        pause();
    }

    if let Some(mode) = transfers {
        let idx = match mode.to_lowercase().as_str() {
            "accept_all" => 0,
            "accept_asking" => 1,
            "reject" => 2,
            other => {
                return Err(ToolError::invalid(
                    format!("unknown transfers mode {other:?}"),
                    "Pass one of: reject, accept_asking, accept_all.",
                ));
            }
        };
        let t_radios: Vec<Element> =
            shown(json!({ "type": "SIRadioButton", "under": root_path, "limit": 10 }))?
                .into_iter()
                .filter(|el| el.under("TransfersScope"))
                .collect();
        if let Some(r) = t_radios.get(idx) {
            if r.value.as_deref() != Some("true") {
                press(r)?;
                pause();
            }
        }
    }

    let tactic_boxes: Vec<Element> =
        shown(json!({ "type": "SICheckBox", "under": root_path, "limit": 10 }))?
            .into_iter()
            .filter(|el| el.under("Tactics"))
            .collect();
    if let (Some(want), Some(cb)) = (use_tactics, tactic_boxes.first()) {
        let cur = cb.value.as_deref() == Some("true");
        if cur != want {
            press(cb)?;
            pause();
        }
    }
    if let (Some(want), Some(cb)) = (use_selection, tactic_boxes.get(1)) {
        let cur = cb.value.as_deref() == Some("true");
        if cur != want {
            press(cb)?;
            pause();
        }
    }

    if !confirm {
        return Ok(json!({
            "started": false,
            "days": days,
            "use_current_tactics": use_tactics,
            "use_current_selection": use_selection,
            "transfers": transfers,
            "note": "Dry-run: GoOnHolidayCard is configured. Pass confirm: true to start the holiday.",
        }));
    }

    let confirm_btn = shown(json!({ "type": "SIText", "under": root_path, "limit": 40 }))?
        .into_iter()
        .find(|el| el.under("GoOnHolidayButton"))
        .ok_or_else(|| not_confirmed(HOLIDAY_CARD, "GoOnHolidayButton not found"))?;
    press(&confirm_btn)?;

    // Wait for the holiday card to close and the game to finish processing (up to ~20s).
    let mut finished = false;
    for _ in 0..50 {
        pause();
        let state = bridge::game_state()?;
        let card_open = state["open_panels"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|p| p.as_str() == Some(HOLIDAY_CARD)));
        let processing = state["is_processing"].as_bool().unwrap_or(false);
        if !card_open && !processing {
            finished = true;
            break;
        }
    }

    Ok(json!({
        "started": true,
        "finished": finished,
        "days": days,
        "use_current_tactics": use_tactics,
        "use_current_selection": use_selection,
        "transfers": transfers,
    }))
}

const JOB_MARKET_REPORT: &str = "JobMarketReport";
const MY_CONTRACT_CARD: &str = "MyCareerMyContractCard";
const CAREER_TAB_LABELS: [&str; 2] = ["Carreira", "Career"];
const JOB_MARKET_LABELS: [&str; 2] = ["Vagas para Treinador", "Job Security"];
const MY_CONTRACT_LABELS: [&str; 2] = ["Contrato", "Contract"];
/// The job market's apply-for-all button sits in this named container.
const APPLY_ALL_JOBS: &str = "apply-for-all-jobs";
/// The contract card's buttons. Its children are unnamed `GenericActionButtonDataWidget`s whose
/// texts have no label id and whose events carry no action id, so the slot tells them apart
/// (ADR 0012 item 2): slot 0 is hidden, 1 is Resign, 2 is Retire, as recorded in English on
/// 2026-12-04, where each press opened its own confirmation.
const CONTRACT_ACTIONS: &str = "action-buttons";
const CONTRACT_RESIGN_SLOT: usize = 1;
const CONTRACT_RETIRE_SLOT: usize = 2;

/// Whether `element` sits under child `slot` of the container at `container`.
fn in_slot(element: &Element, container: &str, slot: usize) -> bool {
    element.path.starts_with(&format!("{container}/{slot}/"))
}

fn open_portal_secondary_entry(
    target_panel: &str,
    tab_labels: &[&str],
    entry_labels: &[&str],
) -> Result<String, ToolError> {
    if !panel_open(target_panel)? && !open_by_event(PORTAL_SCREEN, target_panel)? {
        bridge::open_tab(Some(PORTAL_SCREEN))?;
        wait_for_panel(PORTAL_SCREEN, PORTAL_SCREEN)?;
        let tab = wait_for(PORTAL_SCREEN, "the secondary tab on PortalScreen", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, tab_labels))
                }))
        })?;
        press(&tab)?;
        let menu = wait_for(PORTAL_SCREEN, "the PortalScreen dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let item = shown(json!({ "type": "SIText", "under": menu.path, "limit": 20 }))?
            .into_iter()
            .find(|el| {
                plain(el)
                    .as_deref()
                    .is_some_and(|s| matches_any_label(s, entry_labels))
            })
            .ok_or_else(|| {
                not_confirmed(
                    PORTAL_SCREEN,
                    format!("{target_panel} is absent from the PortalScreen dropdown"),
                )
            })?;
        press(&item)?;
        wait_for_panel(target_panel, target_panel)?;
        pause();
    }
    let root = wait_for(target_panel, &format!("{target_panel} showing"), || {
        Ok(find(json!({ "name": target_panel, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(target_panel)))
    })?;
    Ok(root.path)
}

/// One row of the job market table, read inside its own row container so a long table cannot
/// cut the last row (live 2026-12-04: a 160-text read lost Chile, the fifteenth row).
#[derive(Clone, Debug, Default, PartialEq)]
struct JobRow {
    /// The row's `SelectionCell`: pressing it selects the row (`StreamedListView.SetListSelection`);
    /// pressing a text in the row does not.
    cell: String,
    /// Whether the row's radio toggle reads "true", the row whose advert the screen shows.
    selected: bool,
    club: String,
    competition: Option<String>,
    manager: Option<String>,
    reputation: Option<String>,
    nation: Option<String>,
    position: Option<String>,
    /// "Available", "Applied", or the manager's job security.
    security: Option<String>,
    finances: Option<String>,
}

impl JobRow {
    fn available(&self) -> bool {
        self.manager.as_deref() == Some("-")
            || self
                .security
                .as_deref()
                .is_some_and(|s| contains_label(s, &["disponível", "available"]))
    }

    fn to_json(&self) -> Value {
        json!({
            "club": self.club,
            "competition": self.competition,
            "manager": self.manager,
            "available": self.available(),
            "reputation": self.reputation,
            "nation": self.nation,
            "position": self.position,
            "security": self.security,
            "finances": self.finances,
        })
    }
}

/// Parse one row from the texts under its container, in tree order: the manager ("-" when
/// vacant) and the reputation sit under `container`, club and competition are the two
/// `primary-text`s under `content-container`, the nation under `NationLink`, the league position
/// is named `Position`, and the two texts under none of these are the status and the finances.
fn parse_job_row(cell: &str, selected: bool, texts: &[Element]) -> Option<JobRow> {
    let mut row = JobRow {
        cell: cell.to_string(),
        selected,
        ..JobRow::default()
    };
    let mut names: Vec<String> = Vec::new();
    for el in texts.iter().filter(|el| el.shown) {
        let Some(text) = plain(el) else { continue };
        if el.name.as_deref() == Some("primary-text") && el.under("content-container") {
            names.push(text);
        } else if el.under("NationLink") {
            row.nation = Some(text);
        } else if el.name.as_deref() == Some("Position") {
            row.position = Some(text);
        } else if el.under("container") {
            if names.is_empty() && row.manager.is_none() {
                row.manager = Some(text);
            } else if row.reputation.is_none() {
                row.reputation = Some(text);
            }
        } else if row.security.is_none() {
            row.security = Some(text);
        } else if row.finances.is_none() {
            row.finances = Some(text);
        }
    }
    let mut names = names.into_iter();
    row.club = names.next()?;
    row.competition = names.next();
    Some(row)
}

/// The rows the job market table shows. The table is virtualised: about fifteen rows are built
/// at a time, so a club further down the list is not among them until the list scrolls.
fn job_rows(root: &str) -> Result<Vec<JobRow>, ToolError> {
    let cells = shown(json!({ "type": "SelectionCell", "under": root, "limit": 60 }))?;
    let toggles = shown(json!({ "type": "Toggle", "under": root, "limit": 60 }))?;
    let mut rows = Vec::new();
    for cell in cells {
        let Some((row_path, _)) = cell.path.rsplit_once('/') else {
            continue;
        };
        let selected = toggles
            .iter()
            .any(|toggle| cell.contains(toggle) && toggle.value.as_deref() == Some("true"));
        let texts = find(json!({ "type": "SIText", "under": row_path, "limit": 40 }))?;
        if let Some(row) = parse_job_row(&cell.path, selected, &texts) {
            rows.push(row);
        }
    }
    Ok(rows)
}

/// The table header's "26 Available Jobs".
fn job_market_summary(root: &str) -> Result<Option<String>, ToolError> {
    Ok(
        shown(json!({ "type": "SIText", "under": root, "name": "text", "limit": 40 }))?
            .iter()
            .find(|el| el.under("header") && el.under("JobMarketTableBlock"))
            .and_then(plain),
    )
}

/// The leading number of the header summary, the count of jobs still open to an application.
fn leading_count(summary: Option<&str>) -> Option<u32> {
    let digits: String = summary?
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// The `game_job_market_read` tool: open `JobMarketReport` (`PortalScreen` -> `Carreira` ->
/// `Vagas para Treinador`) and read the job security / available manager positions table.
pub fn job_market_read(arguments: &Value) -> ToolResult {
    let available_only = arguments
        .get("available_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let root_path =
        open_portal_secondary_entry(JOB_MARKET_REPORT, &CAREER_TAB_LABELS, &JOB_MARKET_LABELS)?;
    let summary = job_market_summary(&root_path)?;
    let jobs: Vec<Value> = job_rows(&root_path)?
        .iter()
        .filter(|row| !available_only || row.available())
        .map(JobRow::to_json)
        .collect();

    Ok(json!({
        "summary": summary,
        "available_only": available_only,
        "count": jobs.len(),
        "jobs": jobs,
    }))
}

/// What `game_job_apply` does to a vacancy: the advert's two buttons. Both act at once, with no
/// question and no withdraw seen (live 2026-12-04).
#[derive(Clone, Copy, Debug, PartialEq)]
enum JobAction {
    Apply,
    DeclareInterest,
}

impl JobAction {
    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().replace(['-', ' '], "_").as_str() {
            "apply" => Some(Self::Apply),
            "declare_interest" | "interest" => Some(Self::DeclareInterest),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Apply => "apply",
            Self::DeclareInterest => "declare_interest",
        }
    }

    /// The advert button's ancestor, the same in every language.
    fn anchor(self) -> &'static str {
        match self {
            Self::Apply => "CanApplyForJob",
            Self::DeclareInterest => "CanDeclareInterest",
        }
    }
}

/// The advert beside the table: whose job it shows and whether each button is enabled.
#[derive(Clone, Debug, Default, PartialEq)]
struct JobAdvert {
    /// "Fulham Managerial Position".
    title: Option<String>,
    apply: Option<Element>,
    declare_interest: Option<Element>,
}

impl JobAdvert {
    fn button(&self, action: JobAction) -> Option<&Element> {
        match action {
            JobAction::Apply => self.apply.as_ref(),
            JobAction::DeclareInterest => self.declare_interest.as_ref(),
        }
    }

    /// Whether the advert names `club`: its title starts with the club's name.
    fn names(&self, club: &str) -> bool {
        self.title
            .as_deref()
            .is_some_and(|title| title.to_lowercase().starts_with(&club.to_lowercase()))
    }
}

fn job_advert(root: &str) -> Result<JobAdvert, ToolError> {
    let title = shown(json!({ "type": "SIText", "under": root, "name": "TeamName", "limit": 40 }))?
        .iter()
        .find(|el| el.under("job-advert-container"))
        .and_then(plain);
    let buttons = shown(json!({ "type": "SIButton", "under": root, "limit": 120 }))?;
    let button = |action: JobAction| {
        buttons
            .iter()
            .find(|el| el.under(action.anchor()) && el.under("job-advert-container"))
            .cloned()
    };
    Ok(JobAdvert {
        title,
        apply: button(JobAction::Apply),
        declare_interest: button(JobAction::DeclareInterest),
    })
}

/// Whether two names the game shows are the same, ignoring case and surrounding space.
fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Select the row of `club` and wait until its toggle and the advert both name it. Rows move
/// (an application lifts its row to the top), so the row is always found again by name.
fn select_job(root: &str, club: &str) -> Result<(JobRow, JobAdvert), ToolError> {
    let rows = job_rows(root)?;
    let Some(row) = rows.iter().find(|row| same_name(&row.club, club)).cloned() else {
        let shown: Vec<&str> = rows.iter().map(|row| row.club.as_str()).collect();
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the job market table shows no row for {club:?}"),
            "Pass the club exactly as game_job_market_read names it. The table builds only the rows it shows (about fifteen), so a club further down is not reachable; nothing was pressed.",
        )
        .with_details(json!({ "shown": shown })));
    };
    if !row.selected {
        bridge::ui_press(&row.cell, None, false)?;
    }
    let (held, (row, advert)) = read_until(
        READ_BACK_TRIES,
        || {
            let row = job_rows(root)?
                .into_iter()
                .find(|row| same_name(&row.club, club))
                .unwrap_or_default();
            Ok((row, job_advert(root)?))
        },
        |(row, advert): &(JobRow, JobAdvert)| row.selected && advert.names(club),
    )?;
    if !held {
        return Err(not_confirmed(
            JOB_MARKET_REPORT,
            format!(
                "selecting {club:?} did not show its advert; the advert reads {:?}",
                advert.title
            ),
        ));
    }
    Ok((row, advert))
}

/// The `game_job_apply` tool: apply for a vacancy on the job market, or declare interest in it.
/// Without `confirm` it selects the row and reports which of the two buttons is enabled.
pub fn job_apply(arguments: &Value) -> ToolResult {
    let club = arguments
        .get("club")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "club is required",
                "Pass the club as game_job_market_read names it.",
            )
        })?;
    let action_text = arguments
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("apply");
    let action = JobAction::parse(action_text).ok_or_else(|| {
        ToolError::invalid(
            format!("unknown job action {action_text:?}"),
            "Pass action: apply or declare_interest.",
        )
    })?;
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let root =
        open_portal_secondary_entry(JOB_MARKET_REPORT, &CAREER_TAB_LABELS, &JOB_MARKET_LABELS)?;
    let summary = job_market_summary(&root)?;
    let (row, advert) = select_job(&root, club)?;
    let enabled =
        |advert: &JobAdvert, action: JobAction| advert.button(action).map(|button| button.enabled);
    let state = |row: &JobRow, advert: &JobAdvert| {
        json!({
            "club": row.club,
            "status": row.security,
            "advert": advert.title,
            "apply_enabled": enabled(advert, JobAction::Apply),
            "declare_interest_enabled": enabled(advert, JobAction::DeclareInterest),
        })
    };
    let before = state(&row, &advert);
    let Some(button) = advert.button(action).cloned() else {
        return Err(not_confirmed(
            JOB_MARKET_REPORT,
            format!(
                "the advert of {} shows no {} button",
                row.club,
                action.key()
            ),
        ));
    };
    if !button.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the {} button is disabled for {}", action.key(), row.club),
            "The manager has already done this, or the board does not take applications from him; nothing was pressed.",
        )
        .with_details(before));
    }
    if !confirm {
        return Ok(json!({
            "action": action.key(),
            "confirmed": false,
            "changed": false,
            "summary": summary,
            "before": before,
        }));
    }

    press(&button)?;
    // The button turns disabled at once; an application also takes the job off the header's
    // count and lifts the row to the top (live 2026-12-04, "26 Available Jobs" -> "25").
    let count_before = leading_count(summary.as_deref());
    let (held, (after_summary, after)) = read_until(
        READ_BACK_TRIES,
        || {
            let (row, advert) = select_job(&root, &row.club)?;
            Ok((job_market_summary(&root)?, Some((row, advert))))
        },
        |(after_summary, after): &(Option<String>, Option<(JobRow, JobAdvert)>)| {
            let disabled = after
                .as_ref()
                .is_some_and(|(_, advert)| enabled(advert, action) == Some(false));
            let counted = action != JobAction::Apply
                || match (count_before, leading_count(after_summary.as_deref())) {
                    (Some(before), Some(after)) => after < before,
                    _ => true,
                };
            disabled && counted
        },
    )?;
    let after = after.map(|(row, advert)| state(&row, &advert));
    if !held {
        return Err(not_confirmed(
            JOB_MARKET_REPORT,
            format!(
                "after pressing {} for {} the button is still enabled or the job count did not drop",
                action.key(),
                row.club
            ),
        )
        .with_details(json!({ "before": before, "after": after, "summary": after_summary })));
    }
    Ok(json!({
        "action": action.key(),
        "confirmed": true,
        "changed": true,
        "summary": after_summary,
        "before": before,
        "after": after,
    }))
}

/// The `game_career_manage` tool: read the manager's current contract and job status on
/// `MyCareerMyContractCard` (`PortalScreen` -> `Carreira` -> `Contrato`), and optionally perform
/// `apply_all` (on `JobMarketReport`), `resign`, or `retire` (with `confirm: false` dry-run by
/// default).
pub fn career_manage(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if let Some("apply_all") = action {
        let root_path =
            open_portal_secondary_entry(JOB_MARKET_REPORT, &CAREER_TAB_LABELS, &JOB_MARKET_LABELS)?;
        let summary = job_market_summary(&root_path)?;
        let available_jobs = leading_count(summary.as_deref());
        let btn = shown(json!({ "type": "SIText", "under": root_path, "limit": 30 }))?
            .into_iter()
            .find(|el| el.under(APPLY_ALL_JOBS) && plain(el).is_some())
            .ok_or_else(|| {
                not_confirmed(JOB_MARKET_REPORT, "Apply for all jobs button not found")
            })?;
        if !confirm {
            return Ok(json!({
                "applied": false,
                "dry_run": true,
                "action": "apply_all",
                "confirmed": false,
                "summary": summary,
                "planned_count": available_jobs,
                "next_step": match available_jobs {
                    Some(n) => format!(
                        "Dry run: nothing was submitted. Call game_career_manage with action \"apply_all\", apply: true and expect: {n} to apply for all jobs."
                    ),
                    None => "Dry run: nothing was submitted. Call game_career_manage with action \"apply_all\" and apply: true to apply for all jobs.".to_string(),
                },
            }));
        }
        if arguments.get("expect").is_some() {
            let actual = available_jobs.ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "cannot verify expect count: available jobs header could not be parsed",
                    "Call game_job_market_read to check the job market summary, then retry.",
                )
            })?;
            crate::write_guard::check_expect(arguments, actual as usize, "available jobs")?;
        }
        press(&btn)?;
        let (title, message, handled) = wait_for_modal_and_handle(confirm)?;
        let after_summary = job_market_summary(&root_path)?;
        return Ok(json!({
            "applied": confirm && handled,
            "action": "apply_all",
            "confirmed": confirm && handled,
            "planned_count": available_jobs,
            "summary": after_summary,
            "dialog_handled": handled,
            "dialog_title": title,
            "dialog_message": message,
        }));
    }

    let root_path =
        open_portal_secondary_entry(MY_CONTRACT_CARD, &CAREER_TAB_LABELS, &MY_CONTRACT_LABELS)?;
    let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 80 }))?;

    let find_named = |name: &str| -> Option<String> {
        texts
            .iter()
            .find(|el| el.name.as_deref() == Some(name))
            .and_then(plain)
    };
    let find_value_under = |ancestor: &str| -> Option<String> {
        texts
            .iter()
            .find(|el| el.name.as_deref() == Some("value") && el.under(ancestor))
            .and_then(plain)
    };

    let contract = json!({
        "wage": find_named("wage"),
        "after_tax": find_named("ValueAfterTax"),
        "start_date": find_value_under("StartDate"),
        "expiry_date": find_value_under("ExpiryDate"),
        "time_left": find_value_under("TimeLeftOnContract"),
        "type": find_value_under("Type"),
        "available_jobs": find_named("available-jobs"),
        "board_grade": find_named("grade-value"),
    });

    let Some(act) = action else {
        return Ok(json!({
            "action": null,
            "confirmed": false,
            "contract": contract,
        }));
    };

    let slot = match act.to_lowercase().as_str() {
        "resign" | "demitir-se" => CONTRACT_RESIGN_SLOT,
        "retire" | "reformar-se" => CONTRACT_RETIRE_SLOT,
        other => {
            return Err(ToolError::invalid(
                format!("unknown career action {other:?}"),
                "Pass one of: apply_all, resign, retire (or omit action to read contract).",
            ));
        }
    };

    let buttons = shown(json!({ "name": CONTRACT_ACTIONS, "under": root_path, "limit": 3 }))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            not_confirmed(MY_CONTRACT_CARD, "the contract card has no action-buttons")
        })?;
    let btn = texts
        .into_iter()
        .find(|el| in_slot(el, &buttons.path, slot) && plain(el).is_some())
        .ok_or_else(|| not_confirmed(MY_CONTRACT_CARD, format!("button for {act} not found")))?;

    press(&btn)?;
    let (title, message, handled) = wait_for_modal_and_handle(confirm)?;

    Ok(json!({
        "action": act,
        "confirmed": confirm && handled,
        "dialog_handled": handled,
        "dialog_title": title,
        "dialog_message": message,
        "contract": contract,
    }))
}

const TRANSFER_ACTIVITY_TOOL: &str = "RecruitmentTransferActivityTool";
const TRANSFER_CLAUSES_CARD: &str = "RecruitmentClausesCard";
const TRANSFER_HISTORY_REPORT: &str = "RecruitmentTransferHistoryReport";
const TRANSFERS_TAB_LABELS: [&str; 2] = ["Transferências", "Transfers"];
const TRANSFER_ACTIVITY_LABELS: [&str; 2] = ["Actividade de Transferências", "Transfer Activity"];
const TRANSFER_CLAUSES_LABELS: [&str; 2] = ["Cláusulas", "Clauses"];
const TRANSFER_HISTORY_LABELS: [&str; 2] = ["Histórico de transferências", "Transfer History"];

fn open_recruitment_transfers_entry(
    entry_labels: &[&str],
    target_panel: &str,
) -> Result<String, ToolError> {
    if !panel_open(target_panel)? && !open_by_event(RECRUITMENT_SCREEN, target_panel)? {
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(RECRUITMENT_SCREEN, RECRUITMENT_SCREEN)?;
        let tab = wait_for(
            RECRUITMENT_SCREEN,
            "Transferências tab on RecruitmentScreen",
            || {
                Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                    .into_iter()
                    .find(|el| {
                        el.under(SECONDARY_TABS)
                            && plain(el)
                                .as_deref()
                                .is_some_and(|s| matches_any_label(s, &TRANSFERS_TAB_LABELS))
                    }))
            },
        )?;
        press(&tab)?;
        let menu = wait_for(
            RECRUITMENT_SCREEN,
            "Transferências dropdown opening",
            || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0))
            },
        )?;
        let item = shown(json!({ "type": "SIText", "under": menu.path, "limit": 30 }))?
            .into_iter()
            .find(|el| {
                plain(el)
                    .as_deref()
                    .is_some_and(|s| matches_any_label(s, entry_labels))
            })
            .ok_or_else(|| {
                not_confirmed(
                    RECRUITMENT_SCREEN,
                    format!("entry {entry_labels:?} not found in Transferências dropdown"),
                )
            })?;
        press(&item)?;
        wait_for_panel(target_panel, target_panel)?;
        pause();
    }
    let root = wait_for(target_panel, &format!("{target_panel} showing"), || {
        Ok(find(json!({ "name": target_panel, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(target_panel)))
    })?;
    Ok(root.path)
}

/// The `game_transfer_activity_read` tool: open `RecruitmentTransferActivityTool`
/// (`RecruitmentScreen` -> `Transferências` -> `Actividade de Transferências`) and read active
/// transfer counts, budget/wage impact and active transfer rows, and the selected player's
/// offers with the fees and clauses each carries.
pub fn transfer_activity_read(_arguments: &Value) -> ToolResult {
    let root_path =
        open_recruitment_transfers_entry(&TRANSFER_ACTIVITY_LABELS, TRANSFER_ACTIVITY_TOOL)?;
    let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 120 }))?;

    let find_named = |name: &str| -> Option<String> {
        texts
            .iter()
            .find(|el| el.name.as_deref() == Some(name))
            .and_then(plain)
    };

    let players: Vec<String> = texts
        .iter()
        .filter(|el| el.name.as_deref() == Some("primary-text"))
        .filter_map(plain)
        .collect();

    Ok(json!({
        "activity_tab": find_named("activity-button-text"),
        "dof_offers_tab": find_named("dof-button-text"),
        "transfer_budget": find_named("transfer-budget-value-text"),
        "wage_budget": find_named("wage-budget-value-text"),
        "potential_transfer_impact": find_named("transfer-value-text"),
        "potential_wage_impact": find_named("wage-value-text"),
        "current_spending": find_named("currrent-spending-text"),
        "empty": players.is_empty(),
        "entries": players,
        "selected_player": selected_player(&root_path)?,
        "offers": activity_offers(&root_path)?,
    }))
}

/// The table of the selected player's offers on the activity tool, one row per offer.
const TRANSFERS_TABLE: &str = "transfers-table";
/// A row of a streamed table.
const TABLE_ROW_CLASS: &str = "streamed-table__row";
/// The frame that holds the selected player's name on the activity tool's banner.
const PLAYER_NAME_FRAME: &str = "PlayerNameFrame";

/// The player whose offers the activity tool shows, from its banner.
fn selected_player(root: &str) -> Result<Option<String>, ToolError> {
    let Some(frame) = shown(json!({ "name": PLAYER_NAME_FRAME, "under": root, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    Ok(
        shown(json!({ "type": "SIText", "under": frame.path, "limit": 10 }))?
            .iter()
            .find_map(plain),
    )
}

/// Each offer row of the selected player's table: club, kind, the fees and clauses it carries,
/// its status and its amount.
fn activity_offers(root: &str) -> Result<Vec<Value>, ToolError> {
    let Some(table) = shown(json!({ "name": TRANSFERS_TABLE, "under": root, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        return Ok(Vec::new());
    };
    let rows = shown(json!({ "type": "BindingRoot", "under": table.path, "limit": 60 }))?;
    rows.iter()
        .filter(|row| row.classes.iter().any(|class| class == TABLE_ROW_CLASS))
        .map(|row| {
            let texts = shown(json!({ "type": "SIText", "under": row.path, "limit": 60 }))?;
            let texts: Vec<(Option<String>, String)> = texts
                .iter()
                .filter_map(|text| plain(text).map(|plain| (text.name.clone(), plain)))
                .collect();
            Ok(offer_row(&texts))
        })
        .collect()
}

/// Read one offer row from its texts in tree order, each with its element name: the club is
/// the first `primary-text`, the kind the `text` beside it, the terms every `MainText`, the
/// status `offer-status-text` and the amount the nameless text after the status
/// (`fee (total)`).
pub(crate) fn offer_row(texts: &[(Option<String>, String)]) -> Value {
    let named = |name: &str| {
        texts
            .iter()
            .find(|(n, _)| n.as_deref() == Some(name))
            .map(|(_, text)| text.clone())
    };
    let terms: Vec<&String> = texts
        .iter()
        .filter(|(n, _)| n.as_deref() == Some("MainText"))
        .map(|(_, text)| text)
        .collect();
    let amount = texts
        .iter()
        .skip_while(|(n, _)| n.as_deref() != Some("offer-status-text"))
        .skip(1)
        .find(|(n, _)| n.is_none())
        .map(|(_, text)| text.clone());
    json!({
        "club": named("primary-text"),
        "kind": named("text"),
        "terms": terms,
        "status": named("offer-status-text"),
        "amount": amount,
    })
}

/// Open the transfer clauses card (`RecruitmentScreen` -> Transferências -> Cláusulas) and return
/// its path. A player's report opened from here lists the buy-back entry of a player the club sold
/// with a buy-back clause; opened elsewhere it often does not (live 2026-12-04).
pub(crate) fn open_transfer_clauses_card() -> Result<String, ToolError> {
    open_recruitment_transfers_entry(&TRANSFER_CLAUSES_LABELS, TRANSFER_CLAUSES_CARD)
}

const CLAUSES_SCROLL_STEP: f64 = 400.0;

fn is_toggle_selected(toggle: &Element) -> bool {
    toggle
        .value
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || toggle
            .classes
            .iter()
            .any(|c| c.contains("checked") || c.contains("selected") || c.contains("active"))
}

/// Extract `(player, clause_summary, primary_text_element)` rows from the left-hand list of
/// `RecruitmentClausesCard`.
pub(crate) fn parse_clause_rows(texts: &[Element]) -> Vec<(String, Option<String>, &Element)> {
    let mut rows = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        if texts[i].name.as_deref() == Some("primary-text") && texts[i].under("FrameLeft") {
            let player = plain(&texts[i]).unwrap_or_default();
            let clause_type = texts
                .get(i + 1)
                .filter(|el| el.under("FrameLeft") && el.name.as_deref() != Some("primary-text"))
                .and_then(plain);
            let step = if clause_type.is_some() { 2 } else { 1 };
            rows.push((player, clause_type, &texts[i]));
            i += step;
            continue;
        }
        i += 1;
    }
    rows
}

/// Match a clause row's `primary-text` element to its sibling `ExpandedToggle` (`radio-toggle`)
/// inside the same virtualised list row container.
pub(crate) fn row_toggle<'a>(row_text: &Element, toggles: &'a [Element]) -> Option<&'a Element> {
    toggles
        .iter()
        .filter(|t| t.shown && t.enabled)
        .filter_map(|t| {
            let shared = shared_segments(&row_text.path, &t.path);
            (shared > 0).then_some((shared, t))
        })
        .max_by_key(|(shared, _)| *shared)
        .map(|(_, t)| t)
}

/// Parse the right-hand selected-player clause detail pane of `RecruitmentClausesCard`.
pub(crate) fn parse_selected_clauses(texts: &[Element]) -> Value {
    let right: Vec<&Element> = texts.iter().filter(|el| !el.under("FrameLeft")).collect();
    let club = right
        .iter()
        .find(|el| el.under("ClubLink"))
        .and_then(|el| plain(el));
    let mut items: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < right.len() {
        if right[i].name.as_deref() == Some("clause-title-text") {
            let title = plain(right[i]);
            let mut amount = None;
            let mut description = None;
            let mut j = i + 1;
            while j < right.len() && right[j].name.as_deref() != Some("clause-title-text") {
                match right[j].name.as_deref() {
                    Some("amount-text") if amount.is_none() => amount = plain(right[j]),
                    Some("cluase-description-text") | Some("clause-description-text")
                        if description.is_none() =>
                    {
                        description = plain(right[j]);
                    }
                    _ => {}
                }
                j += 1;
            }
            items.push(json!({
                "title": title,
                "amount": amount,
                "description": description,
            }));
            i = j;
            continue;
        }
        i += 1;
    }
    let first = items.first();
    json!({
        "club": club,
        "title": first.and_then(|item| item["title"].as_str()),
        "amount": first.and_then(|item| item["amount"].as_str()),
        "description": first.and_then(|item| item["description"].as_str()),
        "items": items,
    })
}

fn clause_player_matches(row_player: &str, query: &str) -> bool {
    let ql = query.to_lowercase();
    crate::game::recruitment::same_player(row_player, query)
        || row_player.to_lowercase().contains(&ql)
}

fn find_clauses_list_scroll(root_path: &str) -> Result<Option<Element>, ToolError> {
    let toggles = shown(json!({ "type": "ExpandedToggle", "under": root_path, "limit": 30 }))?;
    let scrolls: Vec<Element> =
        find(json!({ "type": "SIScrollView", "under": root_path, "limit": 10 }))?
            .into_iter()
            .filter(|el| {
                el.shown
                    && el
                        .classes
                        .iter()
                        .any(|c| c == "virtualised-list__scroll-view")
            })
            .collect();
    if let Some(first_toggle) = toggles.first()
        && let Some(owner) = scrolls
            .iter()
            .find(|sv| first_toggle.path.starts_with(&format!("{}/", sv.path)))
    {
        return Ok(Some(owner.clone()));
    }
    Ok(scrolls
        .into_iter()
        .find(|sv| !sv.under("StreamedObjectList")))
}

/// The `game_transfer_clauses_read` tool: open `RecruitmentClausesCard` (`RecruitmentScreen` ->
/// `Transferências` -> `Cláusulas`), optionally switch `tab` (`all`, `in`, `out`,
/// `international_slots`) and/or select `player` to inspect the detailed clause terms.
pub fn transfer_clauses_read(arguments: &Value) -> ToolResult {
    let tab_want = arguments
        .get("tab")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all");
    let want_player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let root_path =
        open_recruitment_transfers_entry(&TRANSFER_CLAUSES_LABELS, TRANSFER_CLAUSES_CARD)?;

    let tab_ancestor = match tab_want.to_lowercase().as_str() {
        "all" | "todos" => "AllTabButton",
        "in" | "entrada" => "InTabButton",
        "out" | "saída" | "saida" => "OutTabButton",
        "international_slots" | "vagas internacionais" => "InternationalSlotsTabButton",
        other => {
            return Err(ToolError::invalid(
                format!("unknown clauses tab {other:?}"),
                "Pass one of: all, in, out, international_slots.",
            ));
        }
    };
    let tab_button = find(json!({ "name": tab_ancestor, "under": root_path, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown && el.enabled)
        .or_else(|| {
            shown(json!({"type": "SIText", "under": root_path, "limit": 40}))
                .ok()
                .and_then(|els| els.into_iter().find(|element| element.under(tab_ancestor)))
        });
    if let Some(button) = tab_button {
        press(&button)?;
        pause();
    } else if tab_ancestor != "AllTabButton" {
        return Err(not_confirmed(
            TRANSFER_CLAUSES_CARD,
            format!("{tab_ancestor} is not available"),
        ));
    }

    let initial_texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;
    let find_named = |texts: &[Element], name: &str| -> Option<String> {
        texts
            .iter()
            .find(|el| el.name.as_deref() == Some(name))
            .and_then(plain)
    };
    let balance = find_named(&initial_texts, "OveralValue");
    let available_budget = find_named(&initial_texts, "AvailableValueText");
    let spent_this_season = find_named(&initial_texts, "SpendingValueText");

    let mut clauses: Vec<Value> = Vec::new();
    let mut collect_viewport = || -> Result<(), ToolError> {
        let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;
        for (player, clause_type, _) in parse_clause_rows(&texts) {
            if !player.is_empty()
                && !clauses.iter().any(|existing| {
                    existing["player"].as_str() == Some(player.as_str())
                        && existing["clause"].as_str() == clause_type.as_deref()
                })
            {
                clauses.push(json!({
                    "player": player,
                    "clause": clause_type,
                }));
            }
        }
        Ok(())
    };

    let list_scroll = find_clauses_list_scroll(&root_path)?;
    if let Some(ref scroll) = list_scroll {
        scan_list(&scroll.path, CLAUSES_SCROLL_STEP, LIST_VIEWS, || {
            collect_viewport()?;
            Ok(None::<()>)
        })?;
    } else {
        collect_viewport()?;
    }

    let selected = if let Some(q) = want_player {
        let matched_name = clauses
            .iter()
            .filter_map(|c| c["player"].as_str())
            .find(|p| clause_player_matches(p, q))
            .map(str::to_string)
            .ok_or_else(|| {
                ToolError::new(
                    Code::NotFound,
                    Backend::GameBridge,
                    format!("no transfer clause row matches {q:?} on tab {tab_want:?}"),
                    "Call game_transfer_clauses_read without player to list all players on this tab.",
                )
            })?;

        let select_visible = || -> Result<Option<Value>, ToolError> {
            let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;
            let toggles =
                shown(json!({ "type": "ExpandedToggle", "under": root_path, "limit": 30 }))?;
            let rows = parse_clause_rows(&texts);
            let Some((row_player, _, row_el)) = rows
                .iter()
                .find(|(p, _, _)| p.eq_ignore_ascii_case(&matched_name))
            else {
                return Ok(None);
            };
            let Some(toggle) = row_toggle(row_el, &toggles) else {
                return Err(not_confirmed(
                    TRANSFER_CLAUSES_CARD,
                    format!("clause row for {row_player:?} has no ExpandedToggle to select"),
                ));
            };
            let before_selected = parse_selected_clauses(&texts);
            let was_selected = is_toggle_selected(toggle);
            if !was_selected {
                press(toggle)?;
            }
            let toggle_path = toggle.path.clone();
            let chosen = poll_for(READ_BACK_TRIES, || {
                let now_texts =
                    shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;
                let now_selected = parse_selected_clauses(&now_texts);
                let now_toggles =
                    shown(json!({ "type": "ExpandedToggle", "under": root_path, "limit": 30 }))?;
                let checked = now_toggles
                    .iter()
                    .find(|t| t.path == toggle_path)
                    .is_some_and(is_toggle_selected);
                let changed = now_selected != before_selected;
                if was_selected || checked || changed {
                    let mut out = now_selected;
                    out["player"] = json!(row_player);
                    return Ok(Some(out));
                }
                Ok(None)
            })?;
            // Confirm that selection actually belongs to the requested row when it wasn't already
            // the active row.
            let Some(chosen) = chosen else {
                let first_player = clauses.first().and_then(|c| c["player"].as_str());
                if first_player == Some(row_player.as_str()) {
                    let mut out = before_selected;
                    out["player"] = json!(row_player);
                    return Ok(Some(out));
                }
                return Err(not_confirmed(
                    TRANSFER_CLAUSES_CARD,
                    format!(
                        "pressed toggle for {row_player:?} but the clause detail pane did not confirm selection"
                    ),
                ));
            };
            Ok(Some(chosen))
        };

        let found = if let Some(ref scroll) = list_scroll {
            scan_list(
                &scroll.path,
                CLAUSES_SCROLL_STEP,
                LIST_VIEWS,
                select_visible,
            )?
        } else {
            select_visible()?
        };
        found.ok_or_else(|| {
            not_confirmed(
                TRANSFER_CLAUSES_CARD,
                format!("could not bring {matched_name:?} into view to select it"),
            )
        })?
    } else {
        let mut sel = parse_selected_clauses(&initial_texts);
        let initial_rows = parse_clause_rows(&initial_texts);
        if let Some((first_player, _, _)) = initial_rows.first() {
            sel["player"] = json!(first_player);
        }
        sel
    };

    Ok(json!({
        "tab": tab_want,
        "balance": balance,
        "available_budget": available_budget,
        "spent_this_season": spent_this_season,
        "count": clauses.len(),
        "clauses": clauses,
        "selected": selected,
    }))
}

/// The `game_transfer_history_read` tool: open `RecruitmentTransferHistoryReport`
/// (`RecruitmentScreen` -> `Transferências` -> `Histórico de transferências`) and read completed
/// incoming and outgoing transfers for the season.
pub fn transfer_history_read(_arguments: &Value) -> ToolResult {
    let root_path =
        open_recruitment_transfers_entry(&TRANSFER_HISTORY_LABELS, TRANSFER_HISTORY_REPORT)?;
    let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;

    let season = texts
        .iter()
        .find(|el| el.name.as_deref() == Some("label") && el.under("dropdown-with-arrows"))
        .and_then(plain);

    let mut transfers_in: Vec<Value> = Vec::new();
    let mut transfers_out: Vec<Value> = Vec::new();
    let mut direction = "in";
    let out_heads = localized(&["saídas (", "out ("]);
    let starts_out = |text: &str| {
        let lower = text.to_lowercase();
        out_heads
            .iter()
            .any(|head| lower.starts_with(head.as_str()))
    };
    let mut i = 0;
    while i < texts.len() {
        let el = &texts[i];
        let Some(txt) = plain(el) else {
            i += 1;
            continue;
        };
        if starts_out(&txt) {
            direction = "out";
            i += 1;
            continue;
        }
        if el.name.as_deref() == Some("primary-text") && el.under("IsPlayer") {
            let date = i.checked_sub(1).and_then(|p| texts.get(p)).and_then(plain);
            let club = texts
                .get(i + 1)
                .filter(|n| n.under("ClubLink"))
                .and_then(plain);
            // Fee is the last non-numeric or currency/loan text before the next row/section.
            let mut fee = None;
            let mut j = i + 2;
            while j < texts.len() && j <= i + 10 {
                let cur = &texts[j];
                if cur.name.as_deref() == Some("primary-text") && cur.under("IsPlayer") {
                    break;
                }
                if let Some(ft) = plain(cur) {
                    if starts_out(&ft) {
                        break;
                    }
                    if cur.under("Loaned")
                        || ft.contains('€')
                        || ft.contains('£')
                        || ft.contains('$')
                        || contains_label(&ft, &["emprest", "livre", "free", "loan"])
                    {
                        fee = Some(ft);
                        j += 1;
                        break;
                    }
                }
                j += 1;
            }
            let row = json!({
                "date": date,
                "player": txt,
                "club": club,
                "fee": fee,
            });
            if direction == "in" {
                transfers_in.push(row);
            } else {
                transfers_out.push(row);
            }
            i = j;
            continue;
        }
        i += 1;
    }

    Ok(json!({
        "season": season,
        "in_count": transfers_in.len(),
        "in": transfers_in,
        "out_count": transfers_out.len(),
        "out": transfers_out,
    }))
}

const ARRANGE_FRIENDLY_CARD: &str = "ArrangeFriendlyCard";
const CALENDAR_FIXTURES_TAB: &str = "CalendarToolFixturesTab";
const AGENDA_LABELS: [&str; 3] = ["Agenda", "Fixture Schedule", "Fixtures"];

/// Strip a trailing fee suffix such as `" (€31.95K)"` or `" (31,95m €)"` from an opponent row in
/// `ArrangeFriendlyCard`, while keeping non-fee parentheticals intact.
pub(crate) fn friendly_club_name(label: &str) -> &str {
    let trimmed = label.trim();
    if let Some((head, tail)) = trimmed.rsplit_once(" (")
        && let Some(inner) = tail.strip_suffix(')')
        && (inner.contains('€')
            || inner.contains('£')
            || inner.contains('$')
            || inner.chars().any(|c| c.is_ascii_digit()))
    {
        return head.trim();
    }
    trimmed
}

/// Check whether `opponent` appears as a scheduled fixture on `CalendarToolFixturesTab` (scanning
/// any virtualised fixture list so dates further down the month are not missed, #88).
fn fixture_in_schedule(opponent: &str) -> Result<bool, ToolError> {
    let club = friendly_club_name(opponent).to_lowercase();
    if club.is_empty() {
        return Ok(false);
    }
    let Some(tab) = find(json!({ "name": CALENDAR_FIXTURES_TAB, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown && el.name.as_deref() == Some(CALENDAR_FIXTURES_TAB))
    else {
        return Ok(false);
    };
    let check_view = || -> Result<Option<()>, ToolError> {
        let texts = shown(json!({ "type": "SIText", "under": tab.path, "limit": 240 }))?;
        let found = texts.iter().any(|el| {
            plain(el).is_some_and(|text| {
                let lower = text.to_lowercase();
                lower == club || (el.under("ClubLink") && lower.contains(&club))
            })
        });
        Ok(found.then_some(()))
    };
    let scroll = find(json!({ "type": "SIScrollView", "under": tab.path, "limit": 6 }))?
        .into_iter()
        .find(|el| {
            el.shown
                && el
                    .classes
                    .iter()
                    .any(|c| c == "virtualised-list__scroll-view")
        });
    if let Some(scroll) = scroll {
        Ok(scan_list(&scroll.path, LIST_STEP, 10, check_view)?.is_some())
    } else {
        Ok(check_view()?.is_some())
    }
}

/// The `game_friendly_arrange` tool: open `ArrangeFriendlyCard` (`PortalScreen` -> `Calendário`
/// -> `Agenda` -> `ArrangeFriendly`), optionally set `venue` (`home`/`away`), list available
/// opponent categories/clubs (when `opponent` is omitted), or pick `opponent` (optionally
/// narrowed by `category`) and confirm the friendly.
pub fn friendly_arrange(arguments: &Value) -> ToolResult {
    let requested_date = arguments["date"]
        .as_str()
        .map(|value| {
            super::profile::parse_date(value).ok_or_else(|| {
                ToolError::invalid(
                    format!("{value:?} is not a valid date"),
                    "Pass date as YYYY-MM-DD.",
                )
            })
        })
        .transpose()?;
    let want_venue = arguments
        .get("venue")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_category = arguments
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_opponent = arguments
        .get("opponent")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    if !panel_open(ARRANGE_FRIENDLY_CARD)? {
        open_portal_secondary_entry(CALENDAR_FIXTURES_TAB, &CALENDAR_TAB_LABELS, &AGENDA_LABELS)?;
        let btn = wait_for(
            CALENDAR_FIXTURES_TAB,
            "ArrangeFriendly button showing",
            || {
                Ok(find(json!({ "name": "ArrangeFriendly", "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.enabled))
            },
        )?;
        press(&btn)?;
        wait_for_panel(ARRANGE_FRIENDLY_CARD, ARRANGE_FRIENDLY_CARD)?;
        pause();
    }

    let root = wait_for(ARRANGE_FRIENDLY_CARD, "ArrangeFriendlyCard showing", || {
        Ok(find(json!({ "name": ARRANGE_FRIENDLY_CARD, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(ARRANGE_FRIENDLY_CARD)))
    })?;

    if let Some(date) = requested_date {
        let widget = shown(json!({"name": "DateSelectorWidget", "under": root.path, "limit": 5}))?
            .into_iter()
            .find(|widget| widget.enabled)
            .ok_or_else(|| not_confirmed(ARRANGE_FRIENDLY_CARD, "date selector is unavailable"))?;
        super::profile::select_calendar_date(ARRANGE_FRIENDLY_CARD, &widget, date)?;
    }

    let date = shown(json!({ "name": "dateSelectedText", "under": root.path, "limit": 3 }))?
        .into_iter()
        .next()
        .and_then(|el| plain(&el));

    if let Some(v) = want_venue {
        let ancestor = match v.to_lowercase().as_str() {
            "home" | "casa" => "Home",
            "away" | "fora" => "Away",
            other => {
                return Err(ToolError::invalid(
                    format!("unknown venue {other:?}"),
                    "Pass home or away.",
                ));
            }
        };
        if let Some(btn) = shown(json!({ "type": "SIButton", "under": root.path, "limit": 15 }))?
            .into_iter()
            .find(|el| el.under(ancestor))
        {
            press(&btn)?;
            pause();
        }
    }

    let opp_dd = wait_for(
        ARRANGE_FRIENDLY_CARD,
        "opponent dropdown on ArrangeFriendlyCard",
        || {
            Ok(find(json!({
                "name": "dropdown-secondary-club-name-icon",
                "under": root.path,
                "limit": 3,
            }))?
            .into_iter()
            .find(|el| el.shown))
        },
    )?;

    let open_opp_menu = || -> Result<Element, ToolError> {
        if let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        {
            return Ok(m);
        }
        press(&opp_dd)?;
        wait_for(ARRANGE_FRIENDLY_CARD, "opponent categories opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })
    };

    let open_cat_submenu = |cat_label: &str| -> Result<String, ToolError> {
        for _ in 0..2 {
            let active_menu = open_opp_menu()?;
            let fresh_dd = dropdown_rows_under(&format!("{}/0", active_menu.path))?
                .into_iter()
                .find(|(lbl, _, _)| lbl == cat_label)
                .and_then(|(_, _, dd)| dd)
                .ok_or_else(|| {
                    not_confirmed(
                        ARRANGE_FRIENDLY_CARD,
                        format!("category {cat_label} disappeared"),
                    )
                })?;
            press(&fresh_dd)?;
            if let Some(m) = poll_for(MENU_TRIES, || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children >= 2))
            })? {
                return Ok(format!("{}/{}", m.path, m.children - 1));
            }
        }
        Err(not_confirmed(
            ARRANGE_FRIENDLY_CARD,
            format!("opponent category submenu {cat_label} did not open"),
        ))
    };

    let menu = open_opp_menu()?;
    let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
    let categories: Vec<String> = top_rows.iter().map(|(lbl, _, _)| lbl.clone()).collect();

    if want_opponent.is_none() {
        let mut clubs_in_cat: Vec<String> = Vec::new();
        if let Some(cat_q) = want_category {
            if let Some(cat_name) = categories
                .iter()
                .find(|c| match_label_score(c, cat_q).is_some())
            {
                let sub = open_cat_submenu(cat_name)?;
                clubs_in_cat = dropdown_rows_under(&sub)?
                    .into_iter()
                    .map(|(lbl, _, _)| lbl)
                    .collect();
            }
        }
        return Ok(json!({
            "arranged": false,
            "date": date,
            "venue": want_venue,
            "categories": categories,
            "opponents": clubs_in_cat,
            "note": "Pass `opponent` (and optionally `category`) to select a club and arrange the friendly.",
        }));
    }

    let opp_q = want_opponent.unwrap();
    let cats_to_search: Vec<String> = if let Some(cat_q) = want_category {
        categories
            .iter()
            .filter(|c| match_label_score(c, cat_q).is_some())
            .cloned()
            .collect()
    } else {
        categories.clone()
    };

    let mut chosen: Option<(String, String, Element)> = None;
    for cat_name in &cats_to_search {
        let Ok(sub) = open_cat_submenu(cat_name) else {
            continue;
        };
        let rows = dropdown_rows_under(&sub)?;
        if let Some((lbl, el, _)) = rows
            .into_iter()
            .find(|(lbl, _, _)| match_label_score(lbl, opp_q).is_some())
        {
            chosen = Some((cat_name.clone(), lbl, el));
            break;
        }
    }

    let Some((matched_cat, matched_opp, opp_el)) = chosen else {
        return Err(ToolError::invalid(
            format!("no friendly opponent matching {opp_q:?}"),
            format!("Searched categories: {}", cats_to_search.join(", ")),
        ));
    };

    press(&opp_el)?;
    pause();

    if !confirm {
        return Ok(json!({
            "arranged": false,
            "date": date,
            "venue": want_venue,
            "category": matched_cat,
            "opponent": matched_opp,
            "note": "Dry-run: opponent selected. Pass confirm: true to confirm the friendly.",
        }));
    }

    let confirm_btn = wait_for(ARRANGE_FRIENDLY_CARD, "Confirm button enabled", || {
        Ok(
            find(json!({ "name": "Confirm", "under": root.path, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.enabled),
        )
    })?;
    press(&confirm_btn)?;
    let (dialog_title, dialog_message, dialog_handled) = wait_for_modal_and_handle(true)?;

    let closed = panel_closes(ARRANGE_FRIENDLY_CARD, 15)?;
    if !closed && !dialog_handled {
        return Err(not_confirmed(
            ARRANGE_FRIENDLY_CARD,
            "Confirm was pressed but ArrangeFriendlyCard did not close",
        ));
    }

    // Read back from CalendarToolFixturesTab instead of reporting arranged purely from the card
    // closing (#88): internal friendlies appear immediately, while external clubs answer a
    // proposal via inbox over the next 1-2 days.
    let fixture_found =
        poll_for(6, || Ok(fixture_in_schedule(&matched_opp)?.then_some(())))?.is_some();
    let status = if fixture_found {
        "confirmed"
    } else {
        "pending"
    };
    let next_step = if fixture_found {
        "The friendly appears in the Fixture Schedule."
    } else {
        "The friendly proposal was sent and the card closed, but the fixture does not appear in the Fixture Schedule yet. External clubs answer friendly proposals via inbox over the next 1-2 days (call game_advance, then game_inbox_list)."
    };

    Ok(json!({
        "arranged": fixture_found,
        "proposed": true,
        "status": status,
        "fixture_found": fixture_found,
        "date": date,
        "venue": want_venue,
        "category": matched_cat,
        "opponent": matched_opp,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "next_step": next_step,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Element, in_slot, tile_with_icon};

    fn element(path: &str, name: &str, classes: &[&str]) -> Element {
        Element::parse(&json!({"path": path, "name": name, "shown": true, "classes": classes}))
    }

    #[test]
    fn tile_with_icon_picks_the_tile_holding_that_icon_class() {
        let tiles = [
            element("p/0/0/3/0", "item-binding-setter", &[]),
            element("p/3/0/3/0", "item-binding-setter", &[]),
        ];
        let icons = [
            element(
                "p/0/0/3/0/0/0/0",
                "action-icon",
                &["badge", "game-concepts-advice-dugout_large"],
            ),
            element(
                "p/3/0/3/0/0/0/0",
                "action-icon",
                &["badge", "game-concepts-transfer_large"],
            ),
        ];
        let tile = tile_with_icon(&icons, &tiles, "game-concepts-transfer_large").unwrap();
        assert_eq!(tile.path, "p/3/0/3/0");
        assert!(tile_with_icon(&icons, &tiles, "game-concepts-jobs_large").is_none());
    }

    #[test]
    fn in_slot_matches_only_that_child_of_the_container() {
        let text = element("c/1/0/0/2", "text", &[]);
        assert!(in_slot(&text, "c", 1));
        assert!(!in_slot(&text, "c", 2));
        assert!(!in_slot(&element("c/10/0", "text", &[]), "c", 1));
    }

    #[test]
    fn offer_row_reads_club_terms_status_and_amount() {
        let n = |name: &str| Some(name.to_owned());
        let texts = vec![
            (n("primary-text"), "Moreirense".to_owned()),
            (n("text"), "Transferência".to_owned()),
            (n("MainText"), "100 000 € em 2 prestações".to_owned()),
            (n("MainText"), "10% da próxima venda".to_owned()),
            (n("offer-status-text"), "Proposta feita".to_owned()),
            (None, "500m € (600m €)".to_owned()),
        ];
        assert_eq!(
            super::offer_row(&texts),
            serde_json::json!({
                "club": "Moreirense",
                "kind": "Transferência",
                "terms": ["100 000 € em 2 prestações", "10% da próxima venda"],
                "status": "Proposta feita",
                "amount": "500m € (600m €)",
            })
        );
        let bare = super::offer_row(&[(n("offer-status-text"), "Proposta feita".to_owned())]);
        assert_eq!(bare["terms"], serde_json::json!([]));
        assert_eq!(bare["amount"], serde_json::Value::Null);
    }

    use super::*;

    #[test]
    fn parses_board_grade_culture_objectives_and_highlights() {
        let rows = vec![
            (Some("grade-value".into()), "17".into()),
            (Some("grade-text".into()), "Deliciados".into()),
            (Some("grade-text".into()), "Radiantes".into()),
            (
                Some("ClubVisionName".into()),
                "Fazer progressos dentro e fora do campo".into(),
            ),
            (None, "Maiores destaques e críticas".into()),
            (None, "Contentes com a Taça MLS.".into()),
            (Some("text".into()), "Plano para 5 anos".into()),
            (
                Some("ClubVisionName".into()),
                "Terminar a MLS nos lugares de meio da tabela".into(),
            ),
            (Some("ImportanceText".into()), "Exigido".into()),
            (Some("ObjectiveProgressText".into()), "Agradados".into()),
        ];
        let parsed = parse_club_vision(&rows);
        assert_eq!(parsed["board_grade"], json!("17"));
        assert_eq!(parsed["board_mood"], json!("Deliciados"));
        assert_eq!(parsed["supporters_mood"], json!("Radiantes"));
        assert_eq!(
            parsed["culture"],
            json!(["Fazer progressos dentro e fora do campo"])
        );
        assert_eq!(parsed["highlights"], json!(["Contentes com a Taça MLS."]));
        assert_eq!(
            parsed["objectives"],
            json!([{
                "objective": "Terminar a MLS nos lugares de meio da tabela",
                "importance": "Exigido",
                "progress": "Agradados",
            }])
        );
    }

    fn el(name: Option<&str>, text: &str, ancestors: &[&str]) -> super::Element {
        super::Element {
            path: String::new(),
            name: name.map(str::to_owned),
            text: Some(text.to_owned()),
            value: None,
            enabled: true,
            shown: true,
            children: 0,
            ancestors: ancestors.iter().map(|a| (*a).to_owned()).collect(),
            classes: Vec::new(),
        }
    }

    /// The texts of the Fulham row as the live table showed them (2026-12-04), in tree order.
    fn fulham_row() -> Vec<super::Element> {
        let mut tooltip = el(
            Some("TeamName"),
            "",
            &["HeaderFrame", "TeamExpect", "tooltip"],
        );
        tooltip.shown = false;
        vec![
            el(None, "-", &["container", "View"]),
            el(
                Some("primary-text"),
                "<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">Fulham</style></link></color>",
                &["content-container", "root", "View"],
            ),
            el(
                Some("primary-text"),
                "<link=\"0\">Premier League</link>",
                &["content-container", "root", "View"],
            ),
            el(None, "National", &["container", "View"]),
            el(
                Some("primary-text"),
                "ENG",
                &["NationLink", "not-null", "View"],
            ),
            el(Some("Position"), "19th", &["PositionValid-Switch", "View"]),
            tooltip,
            el(None, "Available", &["View", "unity-content-container"]),
            el(None, "Okay", &["View", "unity-content-container"]),
        ]
    }

    #[test]
    fn a_job_row_reads_its_own_texts_only() {
        let row = super::parse_job_row("cell", true, &fulham_row()).unwrap();
        assert_eq!(row.club, "Fulham");
        assert_eq!(row.competition.as_deref(), Some("Premier League"));
        assert_eq!(row.manager.as_deref(), Some("-"));
        assert_eq!(row.reputation.as_deref(), Some("National"));
        assert_eq!(row.nation.as_deref(), Some("ENG"));
        assert_eq!(row.position.as_deref(), Some("19th"));
        assert_eq!(row.security.as_deref(), Some("Available"));
        assert_eq!(row.finances.as_deref(), Some("Okay"));
        assert!(row.selected && row.available());

        let mut managed = fulham_row();
        managed[0] = el(None, "Marco Silva", &["container", "View"]);
        managed[7] = el(None, "Secure", &["View", "unity-content-container"]);
        let row = super::parse_job_row("cell", false, &managed).unwrap();
        assert_eq!(row.manager.as_deref(), Some("Marco Silva"));
        assert!(!row.available());

        assert_eq!(
            super::parse_job_row("cell", false, &fulham_row()[3..]),
            None
        );
    }

    #[test]
    fn a_job_action_and_the_job_count_parse() {
        use super::JobAction;
        assert_eq!(JobAction::parse("apply"), Some(JobAction::Apply));
        assert_eq!(
            JobAction::parse("Declare Interest"),
            Some(JobAction::DeclareInterest)
        );
        assert_eq!(
            JobAction::parse("declare-interest"),
            Some(JobAction::DeclareInterest)
        );
        assert_eq!(JobAction::parse("withdraw"), None);
        assert_eq!(super::leading_count(Some("26 Available Jobs")), Some(26));
        assert_eq!(super::leading_count(Some("Jobs")), None);
        assert_eq!(super::leading_count(None), None);
    }

    #[test]
    fn the_advert_names_a_club_by_its_title() {
        let advert = super::JobAdvert {
            title: Some("Fulham Managerial Position".to_owned()),
            ..super::JobAdvert::default()
        };
        assert!(advert.names("fulham"));
        assert!(!advert.names("Ipswich"));
        assert!(!super::JobAdvert::default().names("Fulham"));
    }

    #[test]
    fn job_apply_checks_its_arguments_before_the_game() {
        let code = |args: serde_json::Value| super::job_apply(&args).unwrap_err().code;
        assert_eq!(
            code(serde_json::json!({})),
            crate::reply::Code::InvalidArgument
        );
        assert_eq!(
            code(serde_json::json!({ "club": "Fulham", "action": "withdraw" })),
            crate::reply::Code::InvalidArgument
        );
    }

    #[test]
    fn a_responsibility_finds_its_own_dropdown_and_an_exact_name_first() {
        let at = |path: &str, text: &str| super::Element {
            path: path.to_owned(),
            ..el(Some("RespNameText"), text, &[])
        };
        let base = "0/19/0/0/1/0/0/1/0/0/0/0/0/0/0/1/0/0/0";
        let names = vec![
            at(
                &format!("{base}/0/0/0/0/0"),
                "Handles Team Selection (Benfica)",
            ),
            at(
                &format!("{base}/1/0/0/0/0"),
                "Handles Team Selection (Benfica B)",
            ),
        ];
        let dropdowns: Vec<super::Element> = (0..2)
            .map(|row| at(&format!("{base}/{row}/0/0/1/0/0/0/0/0/0"), ""))
            .collect();
        let found = super::responsibility_matches(&names, "handles team selection (benfica b)");
        assert_eq!(found.len(), 1);
        assert_eq!(
            super::row_dropdown(found[0], &dropdowns).map(|d| d.path.clone()),
            Some(dropdowns[1].path.clone())
        );
        assert_eq!(
            super::responsibility_matches(&names, "Handles Team Selection (Benfica)").len(),
            1
        );
        assert_eq!(
            super::responsibility_matches(&names, "team selection").len(),
            2
        );
        assert!(super::responsibility_matches(&names, "scouting").is_empty());
    }

    #[test]
    fn a_responsibility_assignment_checks_its_arguments_before_the_game() {
        let code =
            |args: serde_json::Value| super::staff_responsibility_assign(&args).unwrap_err().code;
        assert_eq!(
            code(serde_json::json!({ "person": "Rui Costa" })),
            crate::reply::Code::InvalidArgument
        );
        assert_eq!(
            code(serde_json::json!({ "responsibility": "Director of Football" })),
            crate::reply::Code::InvalidArgument
        );
    }

    #[test]
    fn standings_parser_reads_full_10_column_table_in_pt_and_en() {
        let hdr = |col: usize, text: &str| super::Element {
            path: format!("0/tbl/0/0/{col}/0/0"),
            classes: vec!["table-header-xs".into()],
            ..el(Some("text"), text, &["column-headers"])
        };
        let row = |r: usize, pos: &str, team: &str, stats: &[&str]| -> Vec<super::Element> {
            let mut out = vec![
                super::Element {
                    path: format!("0/tbl/2/0/0/{r}/1/0/1"),
                    ..el(Some("Position"), pos, &[])
                },
                super::Element {
                    path: format!("0/tbl/2/0/0/{r}/2/0/0/1"),
                    ..el(Some("primary-text"), team, &["ClubLink"])
                },
            ];
            for (idx, val) in stats.iter().enumerate() {
                out.push(super::Element {
                    path: format!("0/tbl/2/0/0/{r}/{}/0/0", 3 + idx),
                    ..el(None, val, &[])
                });
            }
            out
        };

        for headers in [
            ["Pos", "Equipa", "J", "V", "E", "D", "GM", "GS", "DG", "Pts"],
            [
                "Pos", "Team", "Pld", "W", "D", "L", "For", "Ag", "GD", "Pts",
            ],
        ] {
            let mut texts: Vec<super::Element> =
                headers.iter().enumerate().map(|(i, h)| hdr(i, h)).collect();
            texts.extend(row(
                0,
                "1",
                "Benfica",
                &["11", "11", "0", "0", "28", "6", "22", "33"],
            ));
            texts.extend(row(
                1,
                "2",
                "Sporting CP",
                &["13", "9", "2", "2", "28", "8", "20", "29"],
            ));

            let tables = super::parse_standings_tables(&texts);
            assert_eq!(tables.len(), 1);
            assert_eq!(tables[0].1.len(), 10);
            let rows = &tables[0].2;
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0]["team"], serde_json::json!("Benfica"));
            assert_eq!(rows[0]["played"], serde_json::json!("11"));
            assert_eq!(rows[0]["won"], serde_json::json!("11"));
            assert_eq!(rows[0]["drawn"], serde_json::json!("0"));
            assert_eq!(rows[0]["lost"], serde_json::json!("0"));
            assert_eq!(rows[0]["goals_for"], serde_json::json!("28"));
            assert_eq!(rows[0]["goals_against"], serde_json::json!("6"));
            assert_eq!(rows[0]["goal_difference"], serde_json::json!("22"));
            assert_eq!(rows[0]["points"], serde_json::json!("33"));
            assert_eq!(rows[1]["goal_difference"], serde_json::json!("20"));
            assert_eq!(rows[1]["points"], serde_json::json!("29"));
        }
    }

    #[test]
    fn standings_parser_supports_compact_3_stat_column_table_and_extra_non_numeric_columns() {
        let hdr = |col: usize, text: &str| super::Element {
            path: format!("0/tbl/0/0/{col}/0/0"),
            classes: vec!["table-header-xs".into()],
            ..el(Some("text"), text, &["column-headers"])
        };
        let mut texts = vec![
            hdr(0, "Pos"),
            hdr(1, "Team"),
            hdr(2, "Pld"),
            hdr(3, "Form"),
            hdr(4, "GD"),
            hdr(5, "Pts"),
            super::Element {
                path: "0/tbl/2/0/0/0/1/0/1".into(),
                ..el(Some("Position"), "1", &[])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/2/0/0/1".into(),
                ..el(Some("primary-text"), "Benfica", &["ClubLink"])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/3/0/0".into(),
                ..el(None, "11", &[])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/4/0/0".into(),
                ..el(None, "WWWWW", &[])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/5/0/0".into(),
                ..el(None, "+22", &[])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/6/0/0".into(),
                ..el(None, "33", &[])
            },
        ];
        let tables = super::parse_standings_tables(&texts);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].2[0]["played"], serde_json::json!("11"));
        assert_eq!(tables[0].2[0]["goal_difference"], serde_json::json!("+22"));
        assert_eq!(tables[0].2[0]["points"], serde_json::json!("33"));
        assert!(tables[0].2[0].get("won").is_none());

        // Drop Form header and cell -> plain 3-stat compact layout still works.
        texts.retain(|e| e.text.as_deref() != Some("Form") && e.text.as_deref() != Some("WWWWW"));
        let compact = super::parse_standings_tables(&texts);
        assert_eq!(compact[0].2[0]["played"], serde_json::json!("11"));
        assert_eq!(compact[0].2[0]["goal_difference"], serde_json::json!("+22"));
        assert_eq!(compact[0].2[0]["points"], serde_json::json!("33"));
    }

    #[test]
    fn clause_row_matches_its_own_expanded_toggle_and_parses_multiple_selected_clauses() {
        let base = "0/card/list/0/0";
        let texts = vec![
            super::Element {
                path: format!("{base}/0/1/0/0/1/0"),
                ..el(Some("primary-text"), "Alan Santos", &["FrameLeft"])
            },
            super::Element {
                path: format!("{base}/0/1/0/0/1/1"),
                ..el(None, "Sell On Clause", &["FrameLeft"])
            },
            super::Element {
                path: format!("{base}/2/1/0/0/1/0"),
                ..el(Some("primary-text"), "António Silva", &["FrameLeft"])
            },
            super::Element {
                path: format!("{base}/2/1/0/0/1/1"),
                ..el(None, "4 clauses", &["FrameLeft"])
            },
            super::Element {
                path: "0/card/right/club".into(),
                ..el(Some("primary-text"), "Bournemouth", &["ClubLink"])
            },
            super::Element {
                path: "0/card/right/0/title".into(),
                ..el(Some("clause-title-text"), "Appearance Money", &[])
            },
            super::Element {
                path: "0/card/right/0/amount".into(),
                ..el(Some("amount-text"), "€700K", &[])
            },
            super::Element {
                path: "0/card/right/0/desc".into(),
                ..el(
                    Some("cluase-description-text"),
                    "Benfica will be due €700K after another 3 league appearances.",
                    &[],
                )
            },
            super::Element {
                path: "0/card/right/1/title".into(),
                ..el(Some("clause-title-text"), "Instalments", &[])
            },
            super::Element {
                path: "0/card/right/1/amount".into(),
                ..el(Some("amount-text"), "€4.36M (12-Monthly)", &[])
            },
            super::Element {
                path: "0/card/right/1/desc".into(),
                ..el(
                    Some("cluase-description-text"),
                    "Bournemouth owe another €4.36M instalment",
                    &[],
                )
            },
        ];
        let toggles = vec![
            super::Element {
                path: format!("{base}/0/0/0/0"),
                classes: vec!["radio-toggle".into()],
                ..el(None, "", &[])
            },
            super::Element {
                path: format!("{base}/2/0/0/0"),
                classes: vec!["radio-toggle".into()],
                ..el(None, "", &[])
            },
        ];

        let rows = super::parse_clause_rows(&texts);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].0, "António Silva");
        assert_eq!(rows[1].1.as_deref(), Some("4 clauses"));
        assert_eq!(
            super::row_toggle(rows[1].2, &toggles).map(|t| t.path.as_str()),
            Some("0/card/list/0/0/2/0/0/0")
        );

        let selected = super::parse_selected_clauses(&texts);
        assert_eq!(selected["club"], serde_json::json!("Bournemouth"));
        assert_eq!(selected["title"], serde_json::json!("Appearance Money"));
        assert_eq!(selected["items"].as_array().unwrap().len(), 2);
        assert_eq!(
            selected["items"][1]["title"],
            serde_json::json!("Instalments")
        );
    }

    #[test]
    fn responsibilities_parser_carries_group_across_scrolled_viewports() {
        let texts = vec![
            (
                Some("RespNameText".into()),
                "Negociar a venda de jogadores do Benfica B".into(),
            ),
            (Some("PersonName".into()), "Mário Branco".into()),
            (Some("text".into()), "Assumir controlo".into()),
            (Some("ResponsibilityGroupName".into()), "Contratos".into()),
            (
                Some("RespNameText".into()),
                "Negociar os contratos dos jogadores do Benfica Sub-23s".into(),
            ),
            (Some("PersonName".into()), "Simão Sabrosa".into()),
        ];
        let (rows, last_group) = super::parse_responsibilities_with_group(
            &texts,
            Some("Gerir novas propostas (B)".into()),
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0]["group"],
            serde_json::json!("Gerir novas propostas (B)")
        );
        assert_eq!(
            rows[0]["responsibility"],
            serde_json::json!("Negociar a venda de jogadores do Benfica B")
        );
        assert_eq!(rows[1]["group"], serde_json::json!("Contratos"));
        assert_eq!(last_group.as_deref(), Some("Contratos"));
    }

    #[test]
    fn friendly_club_name_strips_fee_suffix_and_agenda_includes_english_label() {
        assert_eq!(
            super::friendly_club_name("AD Almada 2015 (€31.95K)"),
            "AD Almada 2015"
        );
        assert_eq!(
            super::friendly_club_name("Atlético CP B (32,02m €)"),
            "Atlético CP B"
        );
        assert_eq!(
            super::friendly_club_name("Benfica Under 19s"),
            "Benfica Under 19s"
        );
        assert_eq!(
            super::friendly_club_name("FC Example (B)"),
            "FC Example (B)"
        );
        assert!(super::AGENDA_LABELS.contains(&"Fixture Schedule"));
    }
}
