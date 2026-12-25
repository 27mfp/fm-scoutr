//! Live scouting and recruitment focus screens composed in Rust on the UI bridge primitives
//! (ADR 0011):
//! - `RecruitmentFocusTool` (`RecruitmentScreen` -> "Observação" -> "Foco de Recrutamento")
//! - `RecruitmentScoutAssignmentsCard` (`Observação` -> "Tarefas")
//! - `ScoutingRangeCard` (`Observação` -> "Âmbito de Observação")
//! - `RecruitmentScoutPrioritiesCard` (`Observação` -> "Prioridades do Olheiro")

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::labels;
use crate::game::recruitment::open_player;
use crate::game::secondary_tabs::open_by_event;
use crate::game::ui::{
    Element, MENU_TRIES, MODAL_TRIES, READ_BACK_TRIES, find, matches_any, more_tab, nav_entry,
    not_confirmed, panel_closes, panel_open, panel_opens, pause, plain, poll_for, press,
    read_until, shared_segments, shown, shown_labelled, wait_for, wait_for_panel,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const RECRUITMENT_SCREEN: &str = "RecruitmentScreen";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const MENU: &str = "FloatingElement";
/// Mapped `label_ids.rs` keys used only as older-bridge fallbacks when `open_by_event` returns false.
const SCOUTING_TAB: [&str; 1] = ["observação"];

const FOCUS_TOOL: &str = "RecruitmentFocusTool";
const ASSIGNMENTS_CARD: &str = "RecruitmentScoutAssignmentsCard";
const RANGE_CARD: &str = "ScoutingRangeCard";
const PRIORITIES_CARD: &str = "RecruitmentScoutPrioritiesCard";

const FOCUS_ENTRY: [&str; 1] = ["foco de recrutamento"];
const ASSIGNMENTS_ENTRY: [&str; 1] = ["tarefas"];
const RANGE_ENTRY: [&str; 1] = ["âmbito de observação"];
const PRIORITIES_ENTRY: [&str; 1] = ["prioridades do olheiro"];

/// Navigate `RecruitmentScreen` -> Scouting -> `entry_key` and wait for `target_panel`.
/// Primary path is `open_by_event` (`SelectSubtabEvent`); the label path is only for older bridges.
fn open_scouting_panel(target_panel: &str, entry_key: &[&str]) -> Result<String, ToolError> {
    if !panel_open(target_panel)? && !open_by_event(RECRUITMENT_SCREEN, target_panel)? {
        // Always bring RecruitmentScreen to the front: a player report over it keeps it in
        // open_panels while showing its own tabs instead (live 2026-12-02).
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(target_panel, RECRUITMENT_SCREEN)?;
        let tab = wait_for(target_panel, "the Scouting tab showing", || {
            Ok(shown_labelled(json!({"type": "SIText"}), &SCOUTING_TAB)?
                .into_iter()
                .find(|el| el.under(SECONDARY_TABS)))
        })?;
        press(&tab)?;
        let entry = wait_for(target_panel, "the Scouting menu opening", || {
            let Some(menu) = find(json!({"name": MENU, "limit": 3}))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            let level = format!("{}/{}", menu.path, menu.children.saturating_sub(1));
            Ok(
                shown(json!({"type": "SIText", "under": level, "limit": 30}))?
                    .into_iter()
                    .find(|el| {
                        el.name.as_deref() == Some("NavEntry")
                            && plain(el)
                                .as_deref()
                                .is_some_and(|l| matches_any(l, entry_key))
                    }),
            )
        })?;
        press(&entry)?;
        wait_for_panel(target_panel, target_panel)?;
        pause();
    }
    find(json!({"name": target_panel, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                target_panel,
                format!("{target_panel} is open but no element carries its name"),
            )
        })
}

fn read_texts(root: &str) -> Result<Vec<(Option<String>, String)>, ToolError> {
    let raw = shown(json!({"type": "SIText", "under": root, "limit": 120}))?;
    Ok(raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect())
}

pub(crate) fn parse_focuses(texts: &[(Option<String>, String)]) -> Value {
    let mut header: Option<String> = None;
    let mut focuses: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        if name.as_deref() == Some("HeaderTitle") {
            header = Some(text.clone());
            i += 1;
            continue;
        }
        // Focus row pattern: ("text", region), (None, "34 resultados")
        if name.as_deref() == Some("text")
            && let Some((None, results_text)) = texts.get(i + 1)
            && labels::contains_label(results_text, &["resultado"])
        {
            let count = results_text
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u32>().ok());
            focuses.push(json!({
                "name": text,
                "results": results_text,
                "count": count,
            }));
            i += 2;
            continue;
        }
        i += 1;
    }
    json!({
        "section": "focuses",
        "header": header,
        "count": focuses.len(),
        "focuses": focuses,
    })
}

pub(crate) fn parse_assignments(elements: &[Element]) -> Value {
    let items: Vec<(&Element, String)> = elements
        .iter()
        .filter_map(|el| plain(el).map(|t| (el, t)))
        .collect();
    let mut summary: Option<String> = None;
    let mut scouts: Vec<Value> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let (el, text) = &items[i];
        let name = el.name.as_deref();
        if summary.is_none()
            && name == Some("text")
            && el.ancestors.first().is_some_and(|a| a == "LeftPanel")
        {
            summary = Some(text.clone());
        } else if name == Some("primary-text") && !seen.contains(text) {
            let role = items
                .get(i + 1)
                .filter(|(next_el, _)| {
                    matches!(
                        next_el.name.as_deref(),
                        Some("text") | Some("scout-job-text")
                    )
                })
                .map(|(_, t)| t.clone());
            seen.push(text.clone());
            scouts.push(json!({
                "name": text,
                "role": role,
            }));
        }
        i += 1;
    }
    json!({
        "section": "assignments",
        "summary": summary,
        "scouts_count": scouts.len(),
        "scouts": scouts,
    })
}

pub(crate) fn parse_range(texts: &[(Option<String>, String)]) -> Value {
    let mut budget: Option<String> = None;
    let mut packages: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        if name.as_deref() == Some("scouting-budget-value-text") {
            budget = Some(text.clone());
        } else if name.as_deref() == Some("text")
            && let Some((Some(n1), cost)) = texts.get(i + 1)
            && n1 == "text"
            && (cost.contains('€') || cost.contains('£') || cost.contains('$'))
        {
            let desc = texts
                .get(i + 2)
                .filter(|(n, _)| n.as_deref() == Some("text"))
                .map(|(_, t)| t.clone());
            packages.push(json!({
                "name": text,
                "cost": cost,
                "description": desc,
            }));
            i += 2 + usize::from(desc.is_some());
            continue;
        }
        i += 1;
    }
    json!({
        "section": "range",
        "budget_remaining": budget,
        "packages": packages,
    })
}

fn find_priority_scout(root: &str) -> Result<Option<Element>, ToolError> {
    Ok(
        shown(json!({"type": "SIText", "under": root, "limit": 20}))?
            .into_iter()
            .find(|element| element.under("ScoutViewDropdown") && plain(element).is_some()),
    )
}

fn priority_scout(root: &str) -> Result<Element, ToolError> {
    find_priority_scout(root)?
        .ok_or_else(|| not_confirmed(PRIORITIES_CARD, "the scout filter is unavailable"))
}

/// What the priorities card shows when no scout has an assignment: no scout filter and no player
/// rows, only the game's own message (live 2026-12-03: "De momento, não existem atribuições
/// pendentes para a equipa de observação.").
fn priorities_without_scouts(root: &str, scout: Option<&str>) -> ToolResult {
    let texts = shown(json!({"type": "SIText", "under": root, "limit": 60}))?;
    if texts
        .iter()
        .any(|el| el.under("player-name-button-template"))
    {
        return Err(not_confirmed(
            PRIORITIES_CARD,
            "the scout filter is unavailable",
        ));
    }
    let lines: Vec<String> = texts
        .iter()
        .filter(|el| el.name.is_none())
        .filter_map(plain)
        .collect();
    // An empty card says so ("no pending assignments"); one with no text at all has not loaded.
    if lines.is_empty() {
        return Err(not_confirmed(
            PRIORITIES_CARD,
            "the card shows neither a scout filter nor its empty-state message",
        ));
    }
    if let Some(name) = scout {
        return Err(ToolError::invalid(
            format!("no scout has priorities to filter by {name:?}"),
            "The card lists no scout assignments; give a scout an assignment first.",
        ));
    }
    Ok(
        json!({"section": "priorities", "scout": null, "count": 0, "players": [],
        "empty": true, "lines": lines}),
    )
}

fn scout_priorities(root: &str, scout: Option<&str>) -> ToolResult {
    let mut changed_filter = false;
    let Some(current) = poll_for(READ_BACK_TRIES, || find_priority_scout(root))? else {
        return priorities_without_scouts(root, scout);
    };
    if let Some(name) = scout {
        if plain(&current).is_none_or(|value| !value.eq_ignore_ascii_case(name)) {
            press(&current)?;
            let menu = wait_for(PRIORITIES_CARD, "the scout menu opening", || {
                Ok(shown(json!({"name": MENU, "limit": 8}))?
                    .into_iter()
                    .find(|el| el.children > 0))
            })?;
            let options = super::club::dropdown_rows_under(&format!("{}/0", menu.path))?;
            let (label, row, _) = options
                .iter()
                .find(|(label, _, _)| label.eq_ignore_ascii_case(name))
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!("unknown scout {name:?}"),
                        "Pass an exact scout name as shown by the game.",
                    )
                    .with_details(json!({
                        "scouts": options.iter().map(|(label, _, _)| label).collect::<Vec<_>>()
                    }))
                })?;
            press(row)?;
            changed_filter = true;
            wait_for(
                PRIORITIES_CARD,
                "the scout filter showing the selected name",
                || Ok((plain(&priority_scout(root)?).as_deref() == Some(label)).then_some(())),
            )?;
        }
    }
    let read = || priority_texts(root);
    let texts = if changed_filter {
        // The dropdown label updates before the virtual table rebinds its rows. Give a genuinely
        // empty filter a bounded settling period too, without turning an empty list into an error.
        let mut texts = Vec::new();
        for _ in 0..8 {
            pause();
            texts = read()?;
            if texts
                .iter()
                .any(|el| el.under("player-name-button-template"))
            {
                break;
            }
        }
        texts
    } else {
        read()?
    };
    let players: Vec<_> = texts
        .iter()
        .enumerate()
        .filter_map(|(index, element)| {
            if element.name.as_deref() != Some("primary-text")
                || !element.under("player-name-button-template")
            {
                return None;
            }
            let player = plain(element)?;
            let rank = index
                .checked_sub(1)
                .and_then(|previous| plain(&texts[previous]))
                .filter(|text| text.trim_end_matches(['º', 'ª']).parse::<u32>().is_ok());
            let grade = texts
                .get(index + 1)
                .filter(|text| text.name.as_deref() == Some("grade-text"))
                .and_then(plain);
            Some(json!({"player": player, "rank": rank, "grade": grade}))
        })
        .collect();
    Ok(
        json!({"section": "priorities", "scout": plain(&priority_scout(root)?),
        "count": players.len(), "players": players}),
    )
}

/// The texts of every shown priority row under `root`. One `ui_find` stops at 200 matches, about
/// 15 rows of this table, so each row is read on its own.
fn priority_texts(root: &str) -> Result<Vec<Element>, ToolError> {
    let templates =
        shown(json!({"name": "player-name-button-template", "under": root, "limit": 200}))?;
    let paths: Vec<&str> = templates.iter().map(|el| el.path.as_str()).collect();
    let rows = row_paths(&paths);
    if rows.len() < 2 {
        return shown(json!({"type": "SIText", "under": root, "limit": 200}));
    }
    let mut texts = Vec::new();
    for row in rows {
        texts.extend(shown(
            json!({"type": "SIText", "under": row, "limit": 200}),
        )?);
    }
    Ok(texts)
}

/// The row of each of `paths`, elements at the same place in sibling rows: their longest common
/// path prefix and the one segment after it. Empty for fewer than two paths.
fn row_paths(paths: &[&str]) -> Vec<String> {
    let split: Vec<Vec<&str>> = paths.iter().map(|path| path.split('/').collect()).collect();
    let [first, rest @ ..] = split.as_slice() else {
        return Vec::new();
    };
    if rest.is_empty() {
        return Vec::new();
    }
    let common = rest.iter().fold(first.len(), |common, other| {
        first
            .iter()
            .zip(other)
            .take(common)
            .take_while(|(a, b)| a == b)
            .count()
    });
    let mut rows: Vec<String> = Vec::new();
    for segments in &split {
        if let Some(row) = segments.get(..=common) {
            let row = row.join("/");
            if !rows.contains(&row) {
                rows.push(row);
            }
        }
    }
    rows
}

/// The `game_scouting_read` tool: read live recruitment focuses, scout assignments, scouting range
/// packages, or scout priorities from `RecruitmentScreen` -> "Observação".
pub fn scouting_read(arguments: &Value) -> ToolResult {
    let section = arguments
        .get("section")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("focuses");
    let scout = arguments["scout"].as_str().map(str::trim);
    if scout.is_some() && section != "priorities" {
        return Err(ToolError::invalid(
            "scout requires section priorities",
            "Pass section: priorities.",
        ));
    }
    match section {
        "focuses" => {
            let root = open_scouting_panel(FOCUS_TOOL, &FOCUS_ENTRY)?;
            Ok(parse_focuses(&read_texts(&root)?))
        }
        "assignments" => {
            let root = open_scouting_panel(ASSIGNMENTS_CARD, &ASSIGNMENTS_ENTRY)?;
            let elements = shown(json!({"type": "SIText", "under": root, "limit": 120}))?;
            Ok(parse_assignments(&elements))
        }
        "range" => {
            let root = open_scouting_panel(RANGE_CARD, &RANGE_ENTRY)?;
            read_range(&root)
        }
        "priorities" => {
            let root = open_scouting_panel(PRIORITIES_CARD, &PRIORITIES_ENTRY)?;
            scout_priorities(&root, scout)
        }
        other => Err(ToolError::invalid(
            format!("unknown scouting section {other:?}"),
            "Pass section as focuses, assignments, range or priorities.",
        )),
    }
}

/// The scouting range read with each package's `index` and whether it is the `selected` one,
/// from the card's radio buttons (one per package, in the packages' order).
fn read_range(root: &str) -> ToolResult {
    let mut range = parse_range(&read_texts(root)?);
    let radios = range_radios(root)?;
    let packages = range["packages"].as_array_mut();
    let Some(packages) = packages.filter(|packages| packages.len() == radios.len()) else {
        return Err(not_confirmed(
            RANGE_CARD,
            "the range packages and their radio buttons do not line up",
        ));
    };
    for (index, (package, radio)) in packages.iter_mut().zip(&radios).enumerate() {
        package["index"] = json!(index);
        package["selected"] = json!(radio.value.as_deref() == Some("true"));
    }
    range["selected"] = json!(selected_radio(&radios));
    Ok(range)
}

fn range_radios(root: &str) -> Result<Vec<Element>, ToolError> {
    shown(json!({"type": "SIRadioButton", "under": root, "limit": 20}))
}

fn selected_radio(radios: &[Element]) -> Option<usize> {
    radios
        .iter()
        .position(|radio| radio.value.as_deref() == Some("true"))
}

/// Choose the scouting range package at `index`. The game asks to confirm the new cost;
/// `confirm: false` answers No, and the selection is read back unchanged.
fn manage_range(arguments: &Value) -> ToolResult {
    let index = arguments["index"]
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| {
            ToolError::invalid(
                "section range requires a package index",
                "Use a package index from game_scouting_read section range.",
            )
        })?;
    let confirm = arguments["confirm"].as_bool().unwrap_or(true);
    let root = open_scouting_panel(RANGE_CARD, &RANGE_ENTRY)?;
    let before = read_range(&root)?;
    let packages = before["packages"].as_array().cloned().unwrap_or_default();
    let name = |at: Option<usize>| {
        at.and_then(|at| packages.get(at))
            .map(|p| p["name"].clone())
    };
    let Some(target) = packages.get(index) else {
        return Err(ToolError::invalid(
            "no range package at that index",
            "Use a package index from game_scouting_read section range.",
        )
        .with_details(json!({"packages": packages})));
    };
    let current = before["selected"].as_u64().map(|at| at as usize);
    if current == Some(index) {
        return Ok(
            json!({"section": "range", "selected": target["name"], "index": index,
            "changed": false, "confirmed": confirm}),
        );
    }
    let radios = range_radios(&root)?;
    let radio = radios
        .get(index)
        .filter(|radio| radio.enabled)
        .ok_or_else(|| not_confirmed(RANGE_CARD, "the package's radio button is unavailable"))?;
    press(radio)?;
    let dialog = crate::game::career::answer_dialog(confirm)?;
    let want = if confirm { Some(index) } else { current };
    let after = wait_for(RANGE_CARD, "the range selection after the answer", || {
        let after = read_range(&root)?;
        Ok((after["selected"].as_u64().map(|at| at as usize) == want).then_some(after))
    })?;
    Ok(
        json!({"section": "range", "before": name(current), "selected": name(want),
        "index": want, "changed": confirm, "confirmed": confirm, "dialog": dialog,
        "budget_remaining": after["budget_remaining"]}),
    )
}

/// Each shown priority row: the player's name and the row's path.
fn priority_rows(root: &str) -> Result<Vec<(String, String)>, ToolError> {
    let names =
        shown(json!({"name": "primary-text", "type": "SIText", "under": root, "limit": 200}))?;
    let names: Vec<Element> = names
        .into_iter()
        .filter(|el| el.under("player-name-button-template"))
        .collect();
    let paths: Vec<&str> = names.iter().map(|el| el.path.as_str()).collect();
    let mut rows = row_paths(&paths);
    if rows.is_empty() {
        // One row: the name sits at row/3/0/0/0/0/1/0/0/0 (live 2026-12-03).
        rows = paths
            .iter()
            .filter_map(|path| path.rsplitn(10, '/').nth(9).map(str::to_string))
            .collect();
    }
    Ok(names
        .iter()
        .zip(rows)
        .filter_map(|(el, row)| plain(el).map(|name| (name, row)))
        .collect())
}

/// Put the priorities' scout filter back on its first option (every scout), so a write acts on
/// the whole list the ranks are counted in.
fn reset_priority_filter(root: &str) -> Result<(), ToolError> {
    let Some(current) = find_priority_scout(root)? else {
        return Ok(());
    };
    press(&current)?;
    let menu = wait_for(PRIORITIES_CARD, "the scout menu opening", || {
        Ok(shown(json!({"name": MENU, "limit": 8}))?
            .into_iter()
            .find(|el| el.children > 0))
    })?;
    let options = super::club::dropdown_rows_under(&format!("{}/0", menu.path))?;
    let (label, row, _) = options
        .first()
        .ok_or_else(|| not_confirmed(PRIORITIES_CARD, "the scout filter has no options"))?;
    press(row)?;
    wait_for(PRIORITIES_CARD, "the scout filter on every scout", || {
        Ok((plain(&priority_scout(root)?).as_deref() == Some(label.as_str())).then_some(()))
    })?;
    // The label changes before the table rebinds its rows.
    pause();
    Ok(())
}

const PRIORITISE_BUTTON: &str = "PrioritiseAssignmentButton";
/// The game's own name, misspelt.
const CANCEL_BUTTON: &str = "CancelAssigmentButton";
const ARROW_UP: &str = "ui-concepts-chevron-top_small";
const ARROW_DOWN: &str = "ui-concepts-chevron-down_small";

/// Reorder, prioritise or cancel one player in the scout priorities (every scout's list).
/// `move_up`/`move_down` press the row's arrow, `prioritise` puts the player first, `cancel`
/// takes the player off scouting. None asks to confirm; `confirm: false` checks the action and
/// sends no game event (it only puts the scout filter back on every scout).
fn manage_priorities(arguments: &Value) -> ToolResult {
    let action = arguments["action"]
        .as_str()
        .map(str::trim)
        .unwrap_or_default();
    if !["move_up", "move_down", "prioritise", "cancel"].contains(&action) {
        return Err(ToolError::invalid(
            format!("unknown priorities action {action:?}"),
            "Pass action as move_up, move_down, prioritise or cancel.",
        ));
    }
    let player = arguments["player"]
        .as_str()
        .map(str::trim)
        .filter(|player| !player.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "section priorities requires a player",
                "Pass a player name from game_scouting_read section priorities.",
            )
        })?;
    let confirm = arguments["confirm"].as_bool().unwrap_or(true);
    let root = open_scouting_panel(PRIORITIES_CARD, &PRIORITIES_ENTRY)?;
    reset_priority_filter(&root)?;
    let before = scout_priorities(&root, None)?;
    let names: Vec<String> = before["players"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["player"].as_str().map(str::to_string))
        .collect();
    let at = names
        .iter()
        .position(|name| name.eq_ignore_ascii_case(player))
        .ok_or_else(|| {
            ToolError::invalid(
                format!("no player {player:?} in the scout priorities"),
                "Pass a player name from game_scouting_read section priorities.",
            )
            .with_details(json!({"players": names}))
        })?;
    let player = names[at].clone();
    let rows = priority_rows(&root)?;
    let row = rows
        .iter()
        .find(|(name, _)| *name == player)
        .map(|(_, row)| row.clone())
        .ok_or_else(|| not_confirmed(PRIORITIES_CARD, "the player's row is not rendered"))?;
    let (control, want): (Element, Option<usize>) = match action {
        "move_up" | "move_down" => {
            let icon = if action == "move_up" {
                ARROW_UP
            } else {
                ARROW_DOWN
            };
            let button = find(json!({"under": format!("{row}/2"), "limit": 40}))?
                .into_iter()
                .find(|el| el.classes.iter().any(|class| class == icon))
                .and_then(|icon| {
                    icon.path
                        .rsplit_once('/')
                        .map(|(parent, _)| parent.to_string())
                })
                .ok_or_else(|| not_confirmed(PRIORITIES_CARD, "the row has no arrow"))?;
            let button =
                find(json!({"type": "SIButton", "under": format!("{row}/2"), "limit": 4}))?
                    .into_iter()
                    .find(|el| el.path == button)
                    .ok_or_else(|| not_confirmed(PRIORITIES_CARD, "the row has no arrow button"))?;
            if !button.enabled {
                return Err(ToolError::invalid(
                    format!(
                        "{player} cannot move {}",
                        if action == "move_up" { "up" } else { "down" }
                    ),
                    "The player is already at that end of the list.",
                ));
            }
            let to = if action == "move_up" { at - 1 } else { at + 1 };
            (button, Some(to))
        }
        _ => {
            let name = if action == "prioritise" {
                PRIORITISE_BUTTON
            } else {
                CANCEL_BUTTON
            };
            let button = shown(json!({"name": name, "under": root, "limit": 2}))?
                .into_iter()
                .next()
                .ok_or_else(|| not_confirmed(PRIORITIES_CARD, format!("no {name}")))?;
            (button, (action == "prioritise").then_some(0))
        }
    };
    if !confirm {
        return Ok(
            json!({"section": "priorities", "action": action, "player": player,
            "rank": at + 1, "would_be_rank": want.map(|to| to + 1),
            "changed": false, "confirmed": false}),
        );
    }
    if matches!(action, "prioritise" | "cancel") {
        // The buttons act on the selected rows: select this one (a click on the row) first.
        bridge::ui_press(&format!("{row}/0"), None, false)?;
        wait_for(
            PRIORITIES_CARD,
            "the action enabled by the row's selection",
            || {
                Ok(
                    shown(json!({"name": control.name, "under": root, "limit": 2}))?
                        .into_iter()
                        .find(|el| el.enabled)
                        .map(|_| ()),
                )
            },
        )?;
    }
    press(&control)?;
    let after = wait_for(PRIORITIES_CARD, "the priorities showing the change", || {
        let after = scout_priorities(&root, None)?;
        let names: Vec<&str> = after["players"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["player"].as_str())
            .collect();
        let now = names.iter().position(|name| *name == player);
        let done = match want {
            Some(to) => now == Some(to),
            None => {
                now.is_none() && names.len() + 1 == before["count"].as_u64().unwrap_or(0) as usize
            }
        };
        Ok(done.then_some(after))
    })?;
    Ok(
        json!({"section": "priorities", "action": action, "player": player,
        "before_rank": at + 1, "rank": want.map(|to| to + 1),
        "count": after["count"], "changed": true, "confirmed": true}),
    )
}

/// The `game_scouting_manage` tool: choose the scouting range package, or reorder, prioritise or
/// cancel a player in the scout priorities.
pub fn scouting_manage(arguments: &Value) -> ToolResult {
    match arguments["section"].as_str().map(str::trim) {
        Some("range") => manage_range(arguments),
        Some("priorities") => manage_priorities(arguments),
        _ => Err(ToolError::invalid(
            "section must be range or priorities",
            "Pass section: range (with index) or priorities (with action and player).",
        )),
    }
}

const SHORTLIST_TOOL: &str = "RecruitmentShortlistTool";
const SHORTLIST_TABLE: &str = "playertableshortlist";
/// Mapped `label_ids.rs` keys.
const SHORTLIST_ENTRY: [&str; 1] = ["listas preferenciais"];
const TRANSFER_TAB: [&str; 2] = ["transferência", "transfer"];
const ADD_SHORTLIST_KEY: [&str; 2] = ["juntar à lista preferencial", "add to shortlist"];
const REMOVE_SHORTLIST_KEY: [&str; 2] = ["retirar da lista preferencial", "remove from shortlist"];
const MOVE_SHORTLIST_KEY: [&str; 2] = ["mover para lista preferencial", "move to shortlist"];
const TRANSFER_STATUS_KEY: [&str; 2] = ["situação de transferência", "transfer status"];
/// Fixed 5-option shortlist duration submenu: Indefinitely (0), 1 Month (1), 3 Months (2),
/// 6 Months (3), 1 Year (4).
const SHORTLIST_DURATION_COUNT: usize = 5;
const CHILD_DROPDOWN: &str = "ChildDropdown";

fn open_shortlist_tool() -> Result<String, ToolError> {
    if !panel_open(SHORTLIST_TOOL)? && !open_by_event(RECRUITMENT_SCREEN, SHORTLIST_TOOL)? {
        // Always bring RecruitmentScreen to the foreground (an overlay like PlayerReport keeps
        // RecruitmentScreen in open_panels while replacing the secondary navigation bar).
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(SHORTLIST_TOOL, RECRUITMENT_SCREEN)?;
        pause();
        // The bar shows "Listas Preferenciais" itself when the window is wide enough.
        let (target, folded) =
            wait_for(SHORTLIST_TOOL, "the Shortlists entry or More tab", || {
                if let Some(entry) = nav_entry(&SHORTLIST_ENTRY)? {
                    return Ok(Some((entry, false)));
                }
                Ok(more_tab()?.map(|more| (more, true)))
            })?;
        if folded {
            let more_tab = target;
            press(&more_tab)?;
            let entry = wait_for(SHORTLIST_TOOL, "the Shortlists entry in More menu", || {
                let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0)
                else {
                    return Ok(None);
                };
                let level = format!("{}/{}", menu.path, menu.children.saturating_sub(1));
                Ok(
                    shown(json!({ "type": "SIText", "under": level, "limit": 30 }))?
                        .into_iter()
                        .find(|el| {
                            el.name.as_deref() == Some("NavEntry")
                                && plain(el)
                                    .as_deref()
                                    .is_some_and(|s| matches_any(s, &SHORTLIST_ENTRY))
                        }),
                )
            })?;
            press(&entry)?;
        } else {
            press(&target)?;
        }
        wait_for_panel(SHORTLIST_TOOL, SHORTLIST_TOOL)?;
        pause();
    }
    find(json!({ "name": SHORTLIST_TOOL, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                SHORTLIST_TOOL,
                "RecruitmentShortlistTool is open but no element carries its name",
            )
        })
}

/// Parse shown `SIText` elements under `playertableshortlist` (using relative paths) into rows.
pub(crate) fn parse_shortlist_rows(table_path: &str, elements: &[Element]) -> Vec<Value> {
    let prefix = format!("{table_path}/");
    let mut rows: BTreeMap<usize, BTreeMap<usize, Vec<(Option<String>, String)>>> = BTreeMap::new();
    for el in elements {
        let Some(text) = plain(el) else {
            continue;
        };
        let Some(rel) = el.path.strip_prefix(&prefix) else {
            continue;
        };
        let parts: Vec<&str> = rel.split('/').collect();
        // Table body rows live at 2/0/0/<row_idx>/<col_idx>/...
        if parts.len() >= 5 && parts[0] == "2" {
            if let (Ok(row_idx), Ok(col_idx)) =
                (parts[3].parse::<usize>(), parts[4].parse::<usize>())
            {
                rows.entry(row_idx)
                    .or_default()
                    .entry(col_idx)
                    .or_default()
                    .push((el.name.clone(), text));
            }
        }
    }

    let mut out = Vec::new();
    for cols in rows.into_values() {
        let first_in = |c: usize| -> Option<String> {
            cols.get(&c).and_then(|v| v.first()).map(|(_, t)| t.clone())
        };
        let Some(name) = first_in(2) else {
            continue;
        };
        let age = first_in(3).and_then(|s| s.parse::<u32>().ok());
        let nation = first_in(4);
        let club = first_in(5);
        let pos_cells = cols.get(&6).cloned().unwrap_or_default();
        let position = pos_cells.first().map(|(_, t)| t.clone());
        let role = pos_cells.get(1).map(|(_, t)| t.clone());
        let interest = first_in(7);
        let estimated_value = first_in(8);
        let rec_cells = cols.get(&9).cloned().unwrap_or_default();
        let recommendation_grade = rec_cells
            .iter()
            .find(|(n, _)| n.as_deref() == Some("grade-text"))
            .map(|(_, t)| t.clone());
        let recommendation = rec_cells
            .iter()
            .find(|(n, _)| n.as_deref() == Some("text"))
            .map(|(_, t)| t.clone());
        out.push(json!({
            "name": name,
            "age": age,
            "nation": nation,
            "club": club,
            "position": position,
            "role": role,
            "interest": interest,
            "estimated_value": estimated_value,
            "recommendation_grade": recommendation_grade,
            "recommendation": recommendation,
        }));
    }
    out
}

/// The `game_shortlist_read` tool: open `RecruitmentScreen` -> "Mais" -> "Listas Preferenciais"
/// (`RecruitmentShortlistTool`) and read the active shortlist metadata and players.
pub fn shortlist_read(_arguments: &Value) -> ToolResult {
    let root = open_shortlist_tool()?;
    let header_texts = shown(json!({ "type": "SIText", "under": root, "limit": 80 }))?;
    let mut title = None;
    let mut shortlist_name = None;
    let mut count_label = None;
    for el in &header_texts {
        match el.name.as_deref() {
            Some("shortlist-title") => title = plain(el),
            Some("shortlist-name") => shortlist_name = plain(el),
            Some("shortlist-numbers") => count_label = plain(el),
            _ => {}
        }
    }

    let table = find(json!({ "name": SHORTLIST_TABLE, "under": root, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown);
    let players = if let Some(tbl) = table {
        let tbl_texts = shown(json!({ "type": "SIText", "under": tbl.path, "limit": 400 }))?;
        parse_shortlist_rows(&tbl.path, &tbl_texts)
    } else {
        Vec::new()
    };

    Ok(json!({
        "title": title,
        "shortlist": shortlist_name,
        "count_label": count_label,
        "count": players.len(),
        "players": players,
    }))
}

/// Match a shortlist duration request against the live duration submenu options: exact live
/// label first, then canonical slot index (0..=4 on the 5-option submenu), then substring match.
fn pick_shortlist_duration(options: &[String], want: &str) -> Option<usize> {
    let w = want.trim().to_lowercase();
    if let Some(idx) = options.iter().position(|l| l.trim().to_lowercase() == w) {
        return Some(idx);
    }
    if options.len() == SHORTLIST_DURATION_COUNT {
        let slot = match w.as_str() {
            "indefinitely" | "indefinite" | "indefinidamente" => Some(0),
            "1 month" | "1m" | "1 mês" | "1 mes" => Some(1),
            "3 months" | "3m" | "3 meses" => Some(2),
            "6 months" | "6m" | "6 meses" => Some(3),
            "1 year" | "1y" | "1 ano" => Some(4),
            _ => None,
        };
        if let Some(idx) = slot {
            return Some(idx);
        }
    }
    options
        .iter()
        .position(|l| l.trim().to_lowercase().contains(&w))
}

/// Unicode case-folding shortlist name comparison (trim + full Unicode lowercase).
fn same_shortlist_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Extract the parenthesized shortlist name from a single-list remove label, e.g.
/// `"Remove From Shortlist (Alpha)"` -> `Some("Alpha")`,
/// `"Remove From Shortlist ((Default))"` -> `Some("(Default)")`,
/// `"Retirar da Lista Preferencial ((Predefinida))"` -> `Some("(Predefinida)")`.
fn extract_remove_shortlist(label: &str) -> Option<&str> {
    let trimmed = label.trim();
    let inner = trimmed.strip_suffix(')')?;
    let open = inner.find('(')?;
    let name = inner[open + 1..].trim();
    (!name.is_empty()).then_some(name)
}

#[derive(Clone, Debug)]
struct SubmenuRow {
    label: String,
    label_el: Element,
    child_dd: Option<Element>,
    enabled: bool,
}

fn transfer_menu_open() -> bool {
    find(json!({ "name": MENU, "limit": 3 }))
        .ok()
        .is_some_and(|ms| ms.into_iter().any(|el| el.shown && el.children > 0))
}

fn dismiss_transfer_menu(transfer_tab: &Element) {
    if !transfer_menu_open() {
        return;
    }
    if press(transfer_tab).is_ok() {
        let _ = poll_for(MENU_TRIES, || Ok((!transfer_menu_open()).then_some(())));
    }
}

fn open_transfer_menu(transfer_tab: &Element) -> Result<String, ToolError> {
    press(transfer_tab)?;
    let menu = wait_for("shortlist", "the Transfer dropdown opening", || {
        let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        else {
            return Ok(None);
        };
        let has_transfer_entry =
            shown(json!({ "type": "SIText", "under": format!("{}/0", m.path), "limit": 30 }))?
                .into_iter()
                .filter_map(|el| plain(&el))
                .any(|s| {
                    labels::contains_label(&s, &ADD_SHORTLIST_KEY)
                        || labels::contains_label(&s, &MOVE_SHORTLIST_KEY)
                        || labels::contains_label(&s, &REMOVE_SHORTLIST_KEY)
                        || labels::contains_label(&s, &TRANSFER_STATUS_KEY)
                });
        Ok(has_transfer_entry.then_some(m))
    })?;
    Ok(format!("{}/0", menu.path))
}

fn wait_submenu_level(min_children: usize, description: &str) -> Result<String, ToolError> {
    wait_for("shortlist", description, || {
        let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown)
        else {
            return Ok(None);
        };
        if m.children >= min_children {
            Ok(Some(format!("{}/{}", m.path, min_children - 1)))
        } else {
            Ok(None)
        }
    })
}

fn read_submenu_rows(level_path: &str) -> Result<Vec<SubmenuRow>, ToolError> {
    let rows: Vec<Element> = find(json!({
        "type": "DropdownRow",
        "under": level_path,
        "limit": 50,
    }))?
    .into_iter()
    .filter(|row| row.shown)
    .collect();
    if !rows.is_empty() {
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let Some(label_el) =
                shown(json!({ "type": "SIText", "under": row.path, "limit": 10 }))?
                    .into_iter()
                    .find(|t| t.name.as_deref() != Some("TooltipLabel") && plain(t).is_some())
            else {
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
            let enabled = row.enabled && label_el.enabled;
            out.push(SubmenuRow {
                label: text,
                label_el,
                child_dd,
                enabled,
            });
        }
        return Ok(out);
    }
    Ok(
        shown(json!({ "type": "SIText", "under": level_path, "limit": 50 }))?
            .into_iter()
            .filter(|t| t.name.as_deref() != Some("TooltipLabel"))
            .filter_map(|t| {
                let enabled = t.enabled;
                plain(&t).map(|label| SubmenuRow {
                    label,
                    label_el: t,
                    child_dd: None,
                    enabled,
                })
            })
            .collect(),
    )
}

fn pick_unique_shortlist<'a>(
    rows: &'a [SubmenuRow],
    want: &str,
    context: &str,
) -> Result<&'a SubmenuRow, ToolError> {
    let matches: Vec<&SubmenuRow> = rows
        .iter()
        .filter(|row| same_shortlist_name(&row.label, want))
        .collect();
    let names: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
    match matches.len() {
        1 => {
            if !matches[0].enabled {
                return Err(not_confirmed(
                    "shortlist",
                    format!(
                        "shortlist option {:?} in {context} is disabled",
                        matches[0].label
                    ),
                ));
            }
            Ok(matches[0])
        }
        0 => Err(ToolError::invalid(
            format!("shortlist {want:?} not found in {context}"),
            format!("Available shortlists: {}", names.join(", ")),
        )
        .with_details(json!({ "available_shortlists": names }))),
        _ => Err(ToolError::invalid(
            format!("multiple shortlists match {want:?} in {context}"),
            format!("Available shortlists: {}", names.join(", ")),
        )
        .with_details(json!({ "available_shortlists": names }))),
    }
}

fn select_duration_in_submenu(level_path: &str, duration: &str) -> Result<String, ToolError> {
    let sub_texts = shown(json!({ "type": "SIText", "under": level_path, "limit": 30 }))?;
    let options: Vec<(String, Element)> = sub_texts
        .into_iter()
        .filter(|t| t.name.as_deref() != Some("TooltipLabel"))
        .filter_map(|t| plain(&t).map(|s| (s, t)))
        .collect();
    let option_labels: Vec<String> = options.iter().map(|(s, _)| s.clone()).collect();
    let Some((matched_dur, dur_el)) = pick_shortlist_duration(&option_labels, duration)
        .and_then(|idx| options.get(idx))
        .cloned()
    else {
        let names = options
            .iter()
            .map(|(s, _)| s.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(ToolError::invalid(
            format!("unknown shortlist duration {duration:?}"),
            format!("Available durations: {names}"),
        ));
    };
    if !dur_el.enabled {
        return Err(not_confirmed(
            "shortlist",
            format!("shortlist duration option {matched_dur:?} is disabled"),
        ));
    }
    press(&dur_el)?;
    pause();
    Ok(matched_dur)
}

fn confirm_shortlist_remove_modal() -> Result<bool, ToolError> {
    let mut dialog_confirmed = false;
    if panel_open("GenericModalDialog")?
        && let Some(modal) = find(json!({ "name": "GenericModalDialog", "limit": 3 }))?
            .into_iter()
            .next()
    {
        let modal_texts = shown(json!({ "type": "SIText", "under": modal.path, "limit": 30 }))?;
        if let Some(confirm_btn) = crate::game::career::dialog_button(&modal_texts, true) {
            press(&confirm_btn)?;
            dialog_confirmed = panel_closes("GenericModalDialog", MODAL_TRIES)?;
        }
    }
    Ok(dialog_confirmed)
}

/// Inspect `Remove From Shortlist`'s SUB1 submenu to check whether `want` is among the shortlists
/// the player is already on. Returns `Ok(Some(matched_label))` if uniquely present, `Ok(None)` if
/// absent, or `Err` on ambiguity/empty submenu.
fn find_in_remove_submenu(
    rem_dd: &Element,
    want: &str,
) -> Result<Option<(String, Vec<String>)>, ToolError> {
    press(rem_dd)?;
    let rem_sub1 = wait_submenu_level(2, "shortlist remove submenu opening")?;
    let rem_rows = read_submenu_rows(&rem_sub1)?;
    if rem_rows.is_empty() {
        return Err(not_confirmed(
            "shortlist",
            "Remove From Shortlist submenu has no shortlists",
        ));
    }
    let names: Vec<String> = rem_rows.iter().map(|r| r.label.clone()).collect();
    let matches: Vec<&SubmenuRow> = rem_rows
        .iter()
        .filter(|r| same_shortlist_name(&r.label, want))
        .collect();
    match matches.len() {
        1 => Ok(Some((matches[0].label.clone(), names))),
        0 => Ok(None),
        _ => Err(ToolError::invalid(
            format!("multiple shortlists match {want:?} in Remove From Shortlist submenu"),
            format!("Current shortlists: {}", names.join(", ")),
        )
        .with_details(json!({ "available_shortlists": names }))),
    }
}

/// Maximum number of players allowed in a single `game_shortlist_manage` batch call.
pub(crate) const MAX_SHORTLIST_BATCH: usize = 25;

enum ShortlistTarget<'a> {
    Single(&'a str),
    Batch(Vec<&'a str>),
}

struct ParsedShortlistManage<'a> {
    target: ShortlistTarget<'a>,
    action: String,
    shortlist: Option<&'a str>,
    duration: &'a str,
}

fn clean_shortlist_text<'a>(raw: &'a Value, field: &str, next: &str) -> Result<&'a str, ToolError> {
    raw.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 200 && !s.chars().any(char::is_control))
        .ok_or_else(|| ToolError::invalid(format!("{field} must be a non-empty string"), next))
}

fn parse_shortlist_manage_args(arguments: &Value) -> Result<ParsedShortlistManage<'_>, ToolError> {
    let has_player = arguments.get("player").is_some_and(|v| !v.is_null());
    let has_players = arguments.get("players").is_some_and(|v| !v.is_null());
    if has_player && has_players {
        return Err(ToolError::invalid(
            "pass either `player` or `players`, not both",
            "Use `player` for a single player or `players` for a batch of 1–25 players.",
        ));
    }
    let target = if has_players {
        let list = arguments
            .get("players")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ToolError::invalid(
                    "players must be an array of player names",
                    "Pass 1–25 distinct player names in `players`.",
                )
            })?;
        if list.is_empty() {
            return Err(ToolError::invalid(
                "players must contain at least one player name",
                "Pass 1–25 distinct player names in `players`, or use `player` for one player.",
            ));
        }
        if list.len() > MAX_SHORTLIST_BATCH {
            return Err(ToolError::invalid(
                format!(
                    "players exceeds batch limit ({} > {MAX_SHORTLIST_BATCH})",
                    list.len()
                ),
                format!("Split the batch into chunks of at most {MAX_SHORTLIST_BATCH} players."),
            ));
        }
        let mut parsed: Vec<&str> = Vec::with_capacity(list.len());
        for (i, item) in list.iter().enumerate() {
            let name = clean_shortlist_text(
                item,
                &format!("players[{i}]"),
                "Pass non-empty player names as shown by the game.",
            )?;
            if let Some(prev) = parsed.iter().copied().find(|prev| {
                prev.to_lowercase() == name.to_lowercase()
                    || super::recruitment::same_player(prev, name)
                    || super::recruitment::same_player(name, prev)
            }) {
                return Err(ToolError::invalid(
                    format!("duplicate or colliding player {name:?} (matches {prev:?}) in players"),
                    "Remove duplicate or abbreviated-duplicate player names from `players` and retry.",
                ));
            }
            parsed.push(name);
        }
        ShortlistTarget::Batch(parsed)
    } else if has_player {
        let player = clean_shortlist_text(
            &arguments["player"],
            "player",
            "Pass the player's name (for example from game_recruitment_read or game_shortlist_read).",
        )?;
        ShortlistTarget::Single(player)
    } else {
        return Err(ToolError::invalid(
            "player or players is required",
            "Pass `player` for one player or `players` (1–25 names) for a batch.",
        ));
    };

    let action = match arguments.get("action") {
        None | Some(Value::Null) => "add".to_string(),
        Some(v) => v
            .as_str()
            .map(str::trim)
            .map(str::to_lowercase)
            .ok_or_else(|| {
                ToolError::invalid(
                    "action must be a string",
                    "Pass action as \"add\", \"remove\", or \"move\".",
                )
            })?,
    };
    if !matches!(action.as_str(), "add" | "remove" | "move") {
        return Err(ToolError::invalid(
            format!("unknown action {action:?}"),
            "Pass action as \"add\", \"remove\", or \"move\".",
        ));
    }
    let shortlist = match arguments.get("shortlist") {
        None | Some(Value::Null) => None,
        Some(v) => Some(clean_shortlist_text(
            v,
            "shortlist",
            "Pass the target shortlist name or omit shortlist.",
        )?),
    };
    if action == "move" && shortlist.is_none() {
        return Err(ToolError::invalid(
            "shortlist is required for action=\"move\"",
            "Pass the destination shortlist name (for example from game_shortlists_list).",
        ));
    }
    let duration = match arguments.get("duration") {
        None | Some(Value::Null) => "indefinitely",
        Some(v) => clean_shortlist_text(
            v,
            "duration",
            "Pass a shortlist duration such as \"indefinitely\", \"1 month\", \"3 months\", \"6 months\", \"1 year\", or omit duration.",
        )?,
    };

    Ok(ParsedShortlistManage {
        target,
        action,
        shortlist,
        duration,
    })
}

/// Pre-guard validation shared with `visible_actions::validate_mode` so invalid arguments fail
/// closed before dry-run or bridge calls.
pub(crate) fn validate_shortlist_manage_args(arguments: &Value) -> Result<(), ToolError> {
    parse_shortlist_manage_args(arguments).map(|_| ())
}

/// The `game_shortlist_manage` tool: add, move, or remove one player (`player`) or a batch of
/// 1–25 distinct players (`players`) on the club's shortlists via `PlayerReport` -> "Transfer" /
/// "Transferência" -> "Add To Shortlist" / "Juntar à Lista Preferencial" (single-shortlist
/// duration submenu or multi-shortlist target -> duration submenu), "Move To Shortlist" / "Mover
/// Para Lista Preferencial", or "Remove From Shortlist" / "Retirar da Lista Preferencial".
pub fn shortlist_manage(arguments: &Value) -> ToolResult {
    let parsed = parse_shortlist_manage_args(arguments)?;
    match parsed.target {
        ShortlistTarget::Single(player) => {
            crate::write_guard::check_expect(arguments, 1, "shortlist player")?;
            shortlist_manage_single(player, &parsed.action, parsed.shortlist, parsed.duration)
        }
        ShortlistTarget::Batch(players) => {
            let apply = arguments
                .get("apply")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !apply {
                let mut preview = json!({
                    "applied": false,
                    "dry_run": true,
                    "tool": "game_shortlist_manage",
                    "batch": true,
                    "action": parsed.action,
                    "players": players,
                    "planned_count": players.len(),
                    "next_step": format!(
                        "Dry run: nothing was changed. Review the planned players and call game_shortlist_manage again with apply: true and expect: {} to execute it.",
                        players.len()
                    ),
                });
                if let Some(s) = parsed.shortlist {
                    preview["shortlist"] = json!(s);
                }
                if parsed.action != "remove" {
                    preview["duration"] = json!(parsed.duration);
                }
                return Ok(preview);
            }
            crate::write_guard::check_expect(arguments, players.len(), "shortlist batch players")?;
            shortlist_manage_batch(&players, &parsed.action, parsed.shortlist, parsed.duration)
        }
    }
}

fn shortlist_manage_batch(
    players: &[&str],
    action: &str,
    shortlist: Option<&str>,
    duration: &str,
) -> ToolResult {
    let mut results = Vec::with_capacity(players.len());
    let mut changed_count = 0usize;
    let mut unchanged_count = 0usize;

    for (idx, requested) in players.iter().enumerate() {
        match shortlist_manage_single(requested, action, shortlist, duration) {
            Ok(mut item) => {
                if item["changed"].as_bool() == Some(true) {
                    changed_count += 1;
                } else {
                    unchanged_count += 1;
                }
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("requested_player".into(), json!(requested));
                }
                results.push(item);
            }
            Err(err) => {
                let mut details = json!({
                    "batch": true,
                    "action": action,
                    "failed_index": idx,
                    "failed_player": requested,
                    "completed_count": results.len(),
                    "changed_count": changed_count,
                    "unchanged_count": unchanged_count,
                    "completed": results,
                    "remaining": &players[idx + 1..],
                });
                if let Some(cause) = err.details {
                    details["cause_details"] = *cause;
                }
                let next_step = if results.is_empty() {
                    err.next_step
                } else {
                    format!(
                        "Batch stopped after {} completed player(s); inspect `details.completed`, then fix `details.failed_player` and retry `details.failed_player` with `details.remaining`. ({})",
                        results.len(),
                        err.next_step
                    )
                };
                let mut enriched = ToolError::new(
                    err.code,
                    err.backend,
                    format!(
                        "batch shortlist {action} failed at index {idx} ({requested:?}) after {} completed: {}",
                        results.len(),
                        err.message
                    ),
                    next_step,
                )
                .with_details(details);
                // Never advertise automatic retry once earlier players were already processed.
                if !results.is_empty() {
                    enriched.retryable = false;
                } else {
                    enriched.retryable = err.retryable;
                }
                return Err(enriched);
            }
        }
    }

    let canonical_shortlist = {
        let mut seen: Option<&str> = None;
        let mut consistent = true;
        for item in &results {
            if let Some(s) = item.get("shortlist").and_then(Value::as_str) {
                match seen {
                    None => seen = Some(s),
                    Some(prev) if prev == s => {}
                    Some(_) => {
                        consistent = false;
                        break;
                    }
                }
            }
        }
        if consistent {
            seen.or(shortlist)
        } else {
            shortlist
        }
    };
    let canonical_duration = if action == "remove" || changed_count == 0 {
        None
    } else {
        let mut seen: Option<&str> = None;
        let mut consistent = true;
        for item in &results {
            if item["changed"].as_bool() != Some(true) {
                continue;
            }
            match item.get("duration").and_then(Value::as_str) {
                Some(d) => match seen {
                    None => seen = Some(d),
                    Some(prev) if prev == d => {}
                    Some(_) => {
                        consistent = false;
                        break;
                    }
                },
                None => {
                    consistent = false;
                    break;
                }
            }
        }
        if consistent { seen } else { None }
    };

    let mut reply = json!({
        "changed": changed_count > 0,
        "action": action,
        "batch": true,
        "requested_count": players.len(),
        "changed_count": changed_count,
        "unchanged_count": unchanged_count,
        "results": results,
    });
    if let Some(s) = canonical_shortlist {
        reply["shortlist"] = json!(s);
    }
    if let Some(d) = canonical_duration {
        reply["duration"] = json!(d);
    }
    Ok(reply)
}

fn shortlist_manage_single(
    player: &str,
    action: &str,
    shortlist: Option<&str>,
    duration: &str,
) -> ToolResult {
    let shown_name = open_player(player)?;

    // Open the player's Transfer secondary tab dropdown via mapped `label_ids.rs` key.
    let transfer_tab = wait_for("shortlist", "the Transfer tab on PlayerReport", || {
        Ok(shown_labelled(json!({ "type": "SIText" }), &TRANSFER_TAB)?
            .into_iter()
            .find(|el| el.under(SECONDARY_TABS)))
    })?;

    let result = (|| -> ToolResult {
        let root_menu = open_transfer_menu(&transfer_tab)?;

        let mut add_row: Option<SubmenuRow> = None;
        let mut move_row: Option<SubmenuRow> = None;
        let mut remove_row: Option<SubmenuRow> = None;
        for row in read_submenu_rows(&root_menu)? {
            if labels::contains_label(&row.label, &ADD_SHORTLIST_KEY) {
                add_row = Some(row);
            } else if labels::contains_label(&row.label, &MOVE_SHORTLIST_KEY) {
                move_row = Some(row);
            } else if labels::contains_label(&row.label, &REMOVE_SHORTLIST_KEY) {
                remove_row = Some(row);
            }
        }

        match action {
            "add" => {
                if let Some(ref rem_row) = remove_row
                    && add_row.is_none()
                {
                    if let Some(want) = shortlist {
                        if let Some(ref rem_dd) = rem_row.child_dd {
                            if let Some((matched, _)) = find_in_remove_submenu(rem_dd, want)? {
                                return Ok(json!({
                                    "changed": false,
                                    "already_shortlisted": true,
                                    "action": "add",
                                    "player": shown_name,
                                    "shortlist": matched,
                                }));
                            }
                            return Err(ToolError::invalid(
                                format!(
                                    "shortlist {want:?} is not available to add; {shown_name} is already on all other shortlists"
                                ),
                                "Check available shortlists with game_shortlists_list.",
                            ));
                        }
                        match extract_remove_shortlist(&rem_row.label) {
                            Some(existing) if same_shortlist_name(existing, want) => {
                                return Ok(json!({
                                    "changed": false,
                                    "already_shortlisted": true,
                                    "action": "add",
                                    "player": shown_name,
                                    "shortlist": existing,
                                }));
                            }
                            Some(existing) => {
                                return Err(ToolError::invalid(
                                    format!(
                                        "shortlist {want:?} is not available to add; {shown_name} is already on {existing:?}"
                                    ),
                                    "Check available shortlists with game_shortlists_list or omit shortlist.",
                                ));
                            }
                            None => {
                                return Err(ToolError::invalid(
                                    format!(
                                        "cannot verify target shortlist {want:?}: Remove From Shortlist entry ({:?}) does not name a shortlist",
                                        rem_row.label
                                    ),
                                    "Omit `shortlist` when only one unnamed shortlist exists, or check existing shortlists with game_shortlists_list.",
                                ));
                            }
                        }
                    }
                    let mut reply = json!({
                        "changed": false,
                        "already_shortlisted": true,
                        "action": "add",
                        "player": shown_name,
                    });
                    if rem_row.child_dd.is_none()
                        && let Some(existing) = extract_remove_shortlist(&rem_row.label)
                    {
                        reply["shortlist"] = json!(existing);
                    }
                    return Ok(reply);
                }

                // Fast path: player is already on the requested single shortlist while other
                // shortlists remain available in Add To Shortlist.
                if let Some(want) = shortlist
                    && let Some(ref rem_row) = remove_row
                    && rem_row.child_dd.is_none()
                    && let Some(existing) = extract_remove_shortlist(&rem_row.label)
                    && same_shortlist_name(existing, want)
                {
                    return Ok(json!({
                        "changed": false,
                        "already_shortlisted": true,
                        "action": "add",
                        "player": shown_name,
                        "shortlist": existing,
                    }));
                }

                let Some(add_row) = add_row else {
                    return Err(not_confirmed(
                        "shortlist",
                        format!("Transfer menu for {shown_name} has no Add to Shortlist entry"),
                    ));
                };
                if !add_row.enabled {
                    return Err(not_confirmed(
                        "shortlist",
                        format!("Add To Shortlist entry for {shown_name} is disabled"),
                    ));
                }
                if let Some(dd) = add_row.child_dd {
                    press(&dd)?;
                    let sub1 = wait_submenu_level(2, "shortlist submenu opening")?;
                    let sub1_rows = read_submenu_rows(&sub1)?;
                    if sub1_rows.is_empty() {
                        return Err(not_confirmed(
                            "shortlist",
                            "Add To Shortlist submenu has no options",
                        ));
                    }
                    let is_multi_shortlist = sub1_rows.iter().any(|r| r.child_dd.is_some());
                    if is_multi_shortlist {
                        let chosen = if let Some(want) = shortlist {
                            match pick_unique_shortlist(
                                &sub1_rows,
                                want,
                                "Add To Shortlist submenu",
                            ) {
                                Ok(row) => row,
                                Err(err) => {
                                    // If `want` was absent from Add SUB1 and Remove has a submenu,
                                    // check whether the player is already on `want`.
                                    let missing_from_add = !sub1_rows
                                        .iter()
                                        .any(|r| same_shortlist_name(&r.label, want));
                                    if missing_from_add
                                        && remove_row.as_ref().is_some_and(|r| r.child_dd.is_some())
                                    {
                                        dismiss_transfer_menu(&transfer_tab);
                                        let reopened = open_transfer_menu(&transfer_tab)?;
                                        let fresh_rem_dd = read_submenu_rows(&reopened)?
                                            .into_iter()
                                            .find(|r| {
                                                labels::contains_label(
                                                    &r.label,
                                                    &REMOVE_SHORTLIST_KEY,
                                                )
                                            })
                                            .and_then(|r| r.child_dd);
                                        if let Some(rem_dd) = fresh_rem_dd
                                            && let Some((matched, _)) =
                                                find_in_remove_submenu(&rem_dd, want)?
                                        {
                                            return Ok(json!({
                                                "changed": false,
                                                "already_shortlisted": true,
                                                "action": "add",
                                                "player": shown_name,
                                                "shortlist": matched,
                                            }));
                                        }
                                    }
                                    return Err(err);
                                }
                            }
                        } else if sub1_rows.len() == 1 {
                            if !sub1_rows[0].enabled {
                                return Err(not_confirmed(
                                    "shortlist",
                                    format!(
                                        "shortlist option {:?} in Add To Shortlist submenu is disabled",
                                        sub1_rows[0].label
                                    ),
                                ));
                            }
                            &sub1_rows[0]
                        } else {
                            let names: Vec<&str> =
                                sub1_rows.iter().map(|r| r.label.as_str()).collect();
                            return Err(ToolError::invalid(
                                "multiple shortlists are available; pass `shortlist` to choose which shortlist to add the player to",
                                format!("Available shortlists: {}", names.join(", ")),
                            )
                            .with_details(json!({ "available_shortlists": names })));
                        };
                        if let Some(ref dd2) = chosen.child_dd {
                            press(dd2)?;
                            let sub2 = wait_submenu_level(3, "shortlist duration submenu opening")?;
                            let matched_dur = select_duration_in_submenu(&sub2, duration)?;
                            return Ok(json!({
                                "changed": true,
                                "action": "add",
                                "player": shown_name,
                                "shortlist": chosen.label,
                                "duration": matched_dur,
                            }));
                        }
                        press(&chosen.label_el)?;
                        pause();
                        return Ok(json!({
                            "changed": true,
                            "action": "add",
                            "player": shown_name,
                            "shortlist": chosen.label,
                            "duration": null,
                        }));
                    }
                    if let Some(want) = shortlist {
                        return Err(ToolError::invalid(
                            format!(
                                "cannot verify target shortlist {want:?}: only one shortlist exists and its name is not shown in the Transfer submenu"
                            ),
                            "Omit `shortlist` when only one shortlist exists, or check existing shortlists with game_shortlists_list.",
                        ));
                    }
                    let matched_dur = select_duration_in_submenu(&sub1, duration)?;
                    return Ok(json!({
                        "changed": true,
                        "action": "add",
                        "player": shown_name,
                        "duration": matched_dur,
                    }));
                }
                if let Some(want) = shortlist {
                    return Err(ToolError::invalid(
                        format!(
                            "cannot verify target shortlist {want:?}: Add To Shortlist has no shortlist submenu"
                        ),
                        "Omit `shortlist` or check existing shortlists with game_shortlists_list.",
                    ));
                }
                press(&add_row.label_el)?;
                pause();
                Ok(json!({
                    "changed": true,
                    "action": "add",
                    "player": shown_name,
                    "duration": null,
                }))
            }
            "move" => {
                let want = shortlist.expect("move requires shortlist");
                let Some(move_row) = move_row else {
                    let why = if remove_row.is_none() {
                        format!(
                            "Transfer menu for {shown_name} has no Move To Shortlist entry (player is not currently shortlisted)"
                        )
                    } else {
                        format!(
                            "Transfer menu for {shown_name} has no Move To Shortlist entry (another destination shortlist must exist)"
                        )
                    };
                    return Err(not_confirmed("shortlist", why));
                };
                if !move_row.enabled {
                    return Err(not_confirmed(
                        "shortlist",
                        format!("Move To Shortlist entry for {shown_name} is disabled"),
                    ));
                }
                let Some(dd) = move_row.child_dd else {
                    return Err(not_confirmed(
                        "shortlist",
                        format!(
                            "Move To Shortlist entry for {shown_name} has no destination submenu"
                        ),
                    ));
                };
                press(&dd)?;
                let sub1 = wait_submenu_level(2, "shortlist move destination submenu opening")?;
                let sub1_rows = read_submenu_rows(&sub1)?;
                if sub1_rows.is_empty() {
                    return Err(not_confirmed(
                        "shortlist",
                        "Move To Shortlist submenu has no destination shortlists",
                    ));
                }
                let chosen = pick_unique_shortlist(&sub1_rows, want, "Move To Shortlist submenu")?;
                if let Some(ref dd2) = chosen.child_dd {
                    press(dd2)?;
                    let sub2 = wait_submenu_level(3, "shortlist move duration submenu opening")?;
                    let matched_dur = select_duration_in_submenu(&sub2, duration)?;
                    return Ok(json!({
                        "changed": true,
                        "action": "move",
                        "player": shown_name,
                        "shortlist": chosen.label,
                        "duration": matched_dur,
                    }));
                }
                press(&chosen.label_el)?;
                pause();
                Ok(json!({
                    "changed": true,
                    "action": "move",
                    "player": shown_name,
                    "shortlist": chosen.label,
                    "duration": null,
                }))
            }
            "remove" => {
                if add_row.is_some() && remove_row.is_none() {
                    return Ok(json!({
                        "changed": false,
                        "already_shortlisted": false,
                        "action": "remove",
                        "player": shown_name,
                    }));
                }
                let Some(rem_row) = remove_row else {
                    return Err(not_confirmed(
                        "shortlist",
                        format!(
                            "Transfer menu for {shown_name} has no Remove from Shortlist entry"
                        ),
                    ));
                };
                if !rem_row.enabled {
                    return Err(not_confirmed(
                        "shortlist",
                        format!("Remove From Shortlist entry for {shown_name} is disabled"),
                    ));
                }
                if let Some(dd) = rem_row.child_dd {
                    press(&dd)?;
                    let sub1 = wait_submenu_level(2, "shortlist remove submenu opening")?;
                    let sub1_rows = read_submenu_rows(&sub1)?;
                    if sub1_rows.is_empty() {
                        return Err(not_confirmed(
                            "shortlist",
                            "Remove From Shortlist submenu has no shortlists",
                        ));
                    }
                    let chosen = if let Some(want) = shortlist {
                        pick_unique_shortlist(&sub1_rows, want, "Remove From Shortlist submenu")?
                    } else if sub1_rows.len() == 1 {
                        if !sub1_rows[0].enabled {
                            return Err(not_confirmed(
                                "shortlist",
                                format!(
                                    "shortlist option {:?} in Remove From Shortlist submenu is disabled",
                                    sub1_rows[0].label
                                ),
                            ));
                        }
                        &sub1_rows[0]
                    } else {
                        let names: Vec<&str> = sub1_rows.iter().map(|r| r.label.as_str()).collect();
                        return Err(ToolError::invalid(
                            "player is on multiple shortlists; pass `shortlist` to choose which shortlist to remove them from",
                            format!("Available shortlists: {}", names.join(", ")),
                        )
                        .with_details(json!({ "available_shortlists": names })));
                    };
                    press(&chosen.label_el)?;
                    pause();
                    let dialog_confirmed = confirm_shortlist_remove_modal()?;
                    return Ok(json!({
                        "changed": true,
                        "action": "remove",
                        "player": shown_name,
                        "shortlist": chosen.label,
                        "entry": rem_row.label,
                        "dialog_confirmed": dialog_confirmed,
                    }));
                }
                let named_list = extract_remove_shortlist(&rem_row.label);
                if let Some(want) = shortlist {
                    match named_list {
                        Some(actual) if same_shortlist_name(actual, want) => {}
                        Some(actual) => {
                            return Err(ToolError::invalid(
                                format!(
                                    "refusing to remove {shown_name} from wrong shortlist: menu targets {actual:?}, requested {want:?}"
                                ),
                                format!(
                                    "Pass shortlist: {actual:?} or omit shortlist to remove from {actual:?}."
                                ),
                            )
                            .with_details(json!({
                                "actual_shortlist": actual,
                                "requested_shortlist": want,
                            })));
                        }
                        None => {
                            return Err(ToolError::invalid(
                                format!(
                                    "cannot verify target shortlist {want:?}: Remove From Shortlist entry ({:?}) does not name a shortlist",
                                    rem_row.label
                                ),
                                "Omit `shortlist` when only one unnamed shortlist exists, or check existing shortlists with game_shortlists_list.",
                            ));
                        }
                    }
                }
                press(&rem_row.label_el)?;
                pause();
                let dialog_confirmed = confirm_shortlist_remove_modal()?;
                let mut reply = json!({
                    "changed": true,
                    "action": "remove",
                    "player": shown_name,
                    "entry": rem_row.label,
                    "dialog_confirmed": dialog_confirmed,
                });
                if let Some(actual) = named_list {
                    reply["shortlist"] = json!(actual);
                }
                Ok(reply)
            }
            _ => unreachable!(),
        }
    })();

    if result.is_err() || matches!(&result, Ok(v) if v["changed"] == false) {
        dismiss_transfer_menu(&transfer_tab);
    }
    result
}

const FOCUS_DIALOG: &str = "RecruitmentFocusDialogStepOne";
/// The Create Focus button's wrapper, one per window width. Live FM 27 (2026-12-09, 1920×1080
/// fullscreen) names it `create-focus-max-res-button` ("Criar novo foco"); narrow or tiled
/// windows swap it for `create-focus-small-res-button` ("Criar"); `create-focus-button` is the
/// plain name kept for layouts in between (#179).
const CREATE_FOCUS_BTNS: [&str; 3] = [
    "create-focus-max-res-button",
    "create-focus-button",
    "create-focus-small-res-button",
];
const COMPLETE_FOCUS_BTN: &str = "complete-focus-button";
const IP_TACTICS_PANEL: &str = "ip-TacticsPanel";

/// Confirm an open `GenericModalDialog` by polling for its primary confirm button (`SIButton`
/// `buttons-button-primary-default` / `si-visible-primary` or `dialog_button` `SIText`), pressing
/// it, and verifying the dialog closes (#425). Returns `Ok(false)` when no modal opened, `Ok(true)`
/// once the modal is confirmed closed, or `Err(not_confirmed)` if a modal opened and could not be
/// dismissed (fail closed — never leave a modal open while claiming confirmation).
fn confirm_modal_if_open() -> Result<bool, ToolError> {
    if !panel_opens("GenericModalDialog", 15)? {
        return Ok(false);
    }
    let targets = poll_for(MODAL_TRIES, || {
        let modals = find(json!({ "name": "GenericModalDialog", "limit": 5 }))?;
        let Some(modal) = modals.iter().find(|el| el.shown).or_else(|| modals.first()) else {
            return Ok(None);
        };
        let buttons = shown(json!({ "type": "SIButton", "under": modal.path, "limit": 20 }))?;
        let primary_btn = buttons.into_iter().find(|b| {
            b.enabled
                && (b.name.as_deref() == Some("buttons-button-primary-default")
                    || b.under("buttons-button-primary-default")
                    || b.under("si-visible-primary"))
        });
        let modal_texts = shown(json!({ "type": "SIText", "under": modal.path, "limit": 30 }))?;
        let primary_text = crate::game::career::dialog_button(&modal_texts, true);
        if primary_btn.is_none() && primary_text.is_none() {
            return Ok(None);
        }
        Ok(Some((primary_btn, primary_text)))
    })?;

    let Some((primary_btn, primary_text)) = targets else {
        return Err(not_confirmed(
            "GenericModalDialog",
            "confirmation modal opened without a bindable Confirm button",
        ));
    };

    // Prefer the clickable SIButton over its inner SIText; if the modal stays open after pressing
    // the first candidate, try the alternate once before failing closed.
    let candidates: Vec<Element> = [primary_btn, primary_text].into_iter().flatten().collect();
    for candidate in candidates {
        press(&candidate)?;
        if panel_closes("GenericModalDialog", MODAL_TRIES)? {
            return Ok(true);
        }
    }
    if panel_open("GenericModalDialog")? {
        return Err(not_confirmed(
            "GenericModalDialog",
            "confirmation modal remained open after pressing Confirm",
        ));
    }
    Ok(true)
}

fn edit_focus(arguments: &Value) -> ToolResult {
    let name = arguments["new_name"]
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty() && name.chars().count() <= 25)
        .ok_or_else(|| {
            ToolError::invalid(
                "new_name must contain 1–25 characters",
                "Pass a new recruitment focus name.",
            )
        })?;
    let index = arguments["index"]
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| {
            ToolError::invalid(
                "edit requires a focus index",
                "Use the zero-based index from game_scouting_read.",
            )
        })?;
    let root = open_scouting_panel(FOCUS_TOOL, &FOCUS_ENTRY)?;
    let active = parse_focuses(&read_texts(&root)?);
    let old_name = active["focuses"][index]["name"].as_str().ok_or_else(|| {
        ToolError::invalid(
            "focus index is not on the active list",
            "Call game_scouting_read.",
        )
    })?;
    if old_name == name {
        return Ok(json!({"action": "edit", "name": name, "confirmed": true, "changed": false}));
    }
    if active["focuses"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|row| row["name"] == name)
    {
        return Err(ToolError::invalid(
            "another active focus already has that name",
            "Pass a unique new_name.",
        ));
    }
    let buttons: Vec<_> = shown(json!({"type": "SIButton", "under": root, "limit": 150}))?
        .into_iter()
        .filter(|button| button.under("edit-focus-item"))
        .collect();
    let button = buttons
        .get(index)
        .filter(|button| button.enabled)
        .ok_or_else(|| not_confirmed(FOCUS_TOOL, "the focus edit button is unavailable"))?;
    press(button)?;
    let dialog = wait_for(FOCUS_DIALOG, "the focus editor opening", || {
        Ok(shown(json!({"name": FOCUS_DIALOG, "limit": 5}))?
            .into_iter()
            .next())
    })?;
    let next = wait_for(FOCUS_DIALOG, "the Next button", || {
        Ok(
            shown(json!({"type": "SIButton", "under": dialog.path, "limit": 80}))?
                .into_iter()
                .find(|button| button.enabled && button.under("NextButton")),
        )
    })?;
    press(&next)?;
    let field = wait_for(FOCUS_DIALOG, "the focus name field", || {
        Ok(
            shown(json!({"type": "TextField", "under": dialog.path, "limit": 10}))?
                .into_iter()
                .find(|field| field.enabled && field.value.as_deref() == Some(old_name)),
        )
    })?;
    bridge::ui_set_value(&field.path, json!(name))?;
    let confirm = wait_for(FOCUS_DIALOG, "the Confirm button", || {
        Ok(
            shown(json!({"type": "SIButton", "under": dialog.path, "limit": 80}))?
                .into_iter()
                .find(|button| button.enabled && button.under("ConfirmButtonVisible")),
        )
    })?;
    press(&confirm)?;
    pause();
    confirm_modal_if_open()?;
    wait_for(FOCUS_TOOL, "the renamed focus in the active list", || {
        let after = parse_focuses(&read_texts(&root)?);
        Ok((after["count"] == active["count"]
            && after["focuses"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row["name"] == name))
        .then_some(()))
    })?;
    Ok(
        json!({"action": "edit", "before": old_name, "name": name, "confirmed": true, "changed": true}),
    )
}

/// The trailing-icon button that opens the scout picker (the analyst one is `…-label-1`).
const SCOUT_EDIT: &str = "button-base-trailing-icon-label-0";
const SCOUT_PICKER: &str = "RecruitmentFocusAssignScoutAnalystDialog";
const PICKER_CONFIRM: &str = "buttons-button-primary-default";
const PICKER_CANCEL: &str = "buttons-button-secondary-default";
/// The `ui_press` reply of a row toggled into or out of a multi-selection. An older plugin
/// ignores `toggle` and replaces the selection instead, which would unassign every other scout.
const TOGGLED: &str = "VirtualisationController.UpdateSelection(toggle)";

/// The active focus a scout action names: `name` (case-insensitive) or the 0-based `index` from
/// `game_scouting_read`. Resolved to the focus name once, because saving a focus moves it to the
/// end of the active list.
/// Whether more than one active focus has `name` (case-insensitive), so a write by that name, or
/// by an index that resolves to it, could reach the wrong focus once saving reorders the list.
fn is_ambiguous(names: &[&str], name: &str) -> bool {
    names
        .iter()
        .filter(|other| other.eq_ignore_ascii_case(name))
        .count()
        > 1
}

fn focus_target(arguments: &Value, action: &str) -> Result<String, ToolError> {
    let root = open_scouting_panel(FOCUS_TOOL, &FOCUS_ENTRY)?;
    let active = parse_focuses(&read_texts(&root)?);
    let names: Vec<&str> = active["focuses"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["name"].as_str())
        .collect();
    let found = match (
        arguments["name"].as_str().map(str::trim),
        arguments["index"].as_u64(),
    ) {
        (Some(name), _) if !name.is_empty() => {
            names.iter().find(|focus| focus.eq_ignore_ascii_case(name))
        }
        (_, Some(index)) => usize::try_from(index)
            .ok()
            .and_then(|index| names.get(index)),
        _ => {
            return Err(ToolError::invalid(
                format!("{action} requires a focus name or index"),
                "Pass name or the zero-based index from game_scouting_read.",
            ));
        }
    };
    if let Some(name) = found
        && is_ambiguous(&names, name)
    {
        return Err(ToolError::invalid(
            format!("more than one active focus is called {name:?}"),
            "Rename one with action edit first; a scout change must reach one focus.",
        ));
    }
    found.map(|name| (*name).to_string()).ok_or_else(|| {
        ToolError::invalid(
            "no such active focus",
            "Pass a focus name or index from game_scouting_read.",
        )
        .with_details(json!({"focuses": names}))
    })
}

/// Open the editor of the active focus named `focus` on its second step, where its scouts are.
fn open_focus_editor(focus: &str) -> Result<Element, ToolError> {
    let root = open_scouting_panel(FOCUS_TOOL, &FOCUS_ENTRY)?;
    let active = parse_focuses(&read_texts(&root)?);
    let index = active["focuses"]
        .as_array()
        .into_iter()
        .flatten()
        .position(|row| row["name"] == focus)
        .ok_or_else(|| not_confirmed(FOCUS_TOOL, format!("the focus {focus:?} is not active")))?;
    let button = shown(json!({"type": "SIButton", "under": root, "limit": 150}))?
        .into_iter()
        .filter(|button| button.under("edit-focus-item"))
        .nth(index)
        .filter(|button| button.enabled)
        .ok_or_else(|| not_confirmed(FOCUS_TOOL, "the focus edit button is unavailable"))?;
    press(&button)?;
    let dialog = wait_for(FOCUS_DIALOG, "the focus editor opening", || {
        Ok(shown(json!({"name": FOCUS_DIALOG, "limit": 5}))?
            .into_iter()
            .next())
    })?;
    let next = wait_for(FOCUS_DIALOG, "the Next button", || {
        Ok(
            shown(json!({"type": "SIButton", "under": dialog.path, "limit": 80}))?
                .into_iter()
                .find(|button| button.enabled && button.under("NextButton")),
        )
    })?;
    press(&next)?;
    wait_for(FOCUS_DIALOG, "the focus editor's scouts", || {
        Ok(
            shown(json!({"name": SCOUT_EDIT, "under": dialog.path, "limit": 2}))?
                .into_iter()
                .next(),
        )
    })?;
    Ok(dialog)
}

/// A scout's name in the picker: the text that links to the person (the role beside it does not).
fn person_name(texts: &[Element]) -> Option<String> {
    texts
        .iter()
        .find(|text| {
            text.text
                .as_deref()
                .is_some_and(|raw| raw.contains("<link"))
        })
        .and_then(plain)
}

/// One scout row of the picker: name, whether it is selected, and the row's selection cell.
#[derive(Debug, Clone, PartialEq)]
struct PickerRow {
    name: String,
    selected: bool,
    cell: String,
}

/// The picker's rows, from each row's selection toggle (`ExpandedToggle`, at `row/0/0/0`) and its
/// name (the person link in `row/1`).
fn picker_rows(picker: &Element) -> Result<Vec<PickerRow>, ToolError> {
    let toggles = shown(json!({"type": "ExpandedToggle", "under": picker.path, "limit": 200}))?;
    let paths: Vec<&str> = toggles.iter().map(|toggle| toggle.path.as_str()).collect();
    let mut rows = row_paths(&paths);
    if rows.is_empty() {
        rows = paths
            .iter()
            .filter_map(|path| path.rsplitn(4, '/').nth(3).map(str::to_string))
            .collect();
    }
    let mut out = Vec::new();
    for (row, toggle) in rows.iter().zip(&toggles) {
        let texts = shown(json!({"type": "SIText", "under": format!("{row}/1"), "limit": 4}))?;
        if let Some(name) = person_name(&texts) {
            out.push(PickerRow {
                name,
                selected: toggle.value.as_deref() == Some("true"),
                cell: format!("{row}/0"),
            });
        }
    }
    Ok(out)
}

fn selected_names(rows: &[PickerRow]) -> Vec<String> {
    let mut names: Vec<String> = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.name.clone())
        .collect();
    names.sort();
    names
}

fn sorted(names: &[String]) -> Vec<String> {
    let mut names = names.to_vec();
    names.sort();
    names
}

/// The picker's footer, holding its Cancel and Confirm buttons (the rows hold many more buttons).
const PICKER_ACTIONS: &str = "notifications-modal-dialog-actions-default-unpacked";

/// Press the footer button carrying `class` under `root`.
fn press_class(root: &str, class: &str, step: &str) -> Result<(), ToolError> {
    let actions = shown(json!({"name": PICKER_ACTIONS, "under": root, "limit": 2}))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, "the dialog shows no action buttons"))?;
    let button = shown(json!({"type": "SIButton", "under": actions.path, "limit": 10}))?
        .into_iter()
        .find(|button| button.enabled && button.classes.iter().any(|c| c == class))
        .ok_or_else(|| not_confirmed(step, format!("no {class} button")))?;
    press(&button)?;
    Ok(())
}

/// Leave the focus editor without saving: cancel the picker if it is open, cancel the editor and
/// confirm the discard. Every failure between opening the editor and committing comes here.
fn discard_focus_editor() -> Result<(), ToolError> {
    if let Some(picker) = shown(json!({"name": SCOUT_PICKER, "limit": 2}))?
        .into_iter()
        .next()
    {
        press_class(&picker.path, PICKER_CANCEL, SCOUT_PICKER)?;
        panel_closes(SCOUT_PICKER, MODAL_TRIES)?;
    }
    let Some(dialog) = shown(json!({"name": FOCUS_DIALOG, "limit": 2}))?
        .into_iter()
        .next()
    else {
        return Ok(());
    };
    let cancel = shown(json!({"type": "SIButton", "under": dialog.path, "limit": 200}))?
        .into_iter()
        .find(|button| button.enabled && button.under("CancelButton"))
        .ok_or_else(|| not_confirmed(FOCUS_DIALOG, "the focus editor has no Cancel button"))?;
    press(&cancel)?;
    crate::game::career::answer_dialog(true)?;
    if !panel_closes(FOCUS_DIALOG, MODAL_TRIES)? {
        return Err(not_confirmed(FOCUS_DIALOG, "the focus editor stayed open"));
    }
    Ok(())
}

/// Run `step` on the open focus editor, discarding the editor when it fails.
fn or_discard<T>(step: impl FnOnce() -> Result<T, ToolError>) -> Result<T, ToolError> {
    step().inspect_err(|_| {
        let _ = discard_focus_editor();
    })
}

/// Open the scout picker from the open focus editor and read its rows. The editor's scout chips
/// are virtualised (only those in view render), so the picker's selection is what the focus's
/// scouts are read from.
fn open_picker(dialog: &Element) -> Result<(Element, Vec<PickerRow>), ToolError> {
    let edit = shown(json!({"type": "SIButton", "under": dialog.path, "limit": 200}))?
        .into_iter()
        .find(|button| button.enabled && button.under(SCOUT_EDIT))
        .ok_or_else(|| not_confirmed(FOCUS_DIALOG, "the scouts' Edit button is unavailable"))?;
    press(&edit)?;
    let picker = wait_for(SCOUT_PICKER, "the scout picker opening", || {
        Ok(shown(json!({"name": SCOUT_PICKER, "limit": 2}))?
            .into_iter()
            .next())
    })?;
    let rows = wait_for(SCOUT_PICKER, "the scout picker's rows", || {
        let rows = picker_rows(&picker)?;
        Ok((!rows.is_empty()).then_some(rows))
    })?;
    Ok((picker, rows))
}

/// The scouts saved on the active focus named `focus`: open its editor and picker, read the
/// selection, and leave both unchanged.
fn saved_scouts(focus: &str) -> Result<Vec<String>, ToolError> {
    let dialog = open_focus_editor(focus)?;
    let (_, rows) = or_discard(|| open_picker(&dialog))?;
    discard_focus_editor()?;
    Ok(selected_names(&rows))
}

/// `assign_scout` / `unassign_scout`: add a scout to, or take one off, the active focus named by
/// `name` or `index`. The scout picker is a multi-selection; one row is toggled, as a Ctrl+click does, so
/// the focus keeps its other scouts. `confirm: false` makes the change in the editor, reports it
/// as `would_be` and discards it.
fn assign_scout(arguments: &Value, assign: bool) -> ToolResult {
    let action = if assign {
        "assign_scout"
    } else {
        "unassign_scout"
    };
    let scout = arguments["scout"]
        .as_str()
        .map(str::trim)
        .filter(|scout| !scout.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                format!("{action} requires a scout"),
                "Pass the scout's name as the game shows it.",
            )
        })?;
    let confirm = arguments["confirm"].as_bool().unwrap_or(true);
    let focus = focus_target(arguments, action)?;
    let dialog = open_focus_editor(&focus)?;
    let (picker, rows) = or_discard(|| open_picker(&dialog))?;
    let before = selected_names(&rows);
    let Some(row) = rows.iter().find(|row| row.name.eq_ignore_ascii_case(scout)) else {
        discard_focus_editor()?;
        return Err(ToolError::invalid(
            format!("no scout {scout:?} in the picker"),
            "Pass a scout name from the listed scouts.",
        )
        .with_details(json!({"scouts": rows.iter().map(|row| &row.name).collect::<Vec<_>>()})));
    };
    if row.selected == assign {
        discard_focus_editor()?;
        return Ok(json!({"action": action, "focus": focus, "scout": row.name,
            "scouts": before, "changed": false, "confirmed": confirm}));
    }
    let after = or_discard(|| toggle_scout(&picker, &before, row, assign))?;
    if !confirm {
        discard_focus_editor()?;
        let kept = saved_scouts(&focus)?;
        if kept != before {
            return Err(not_confirmed(
                FOCUS_DIALOG,
                "discarding the editor did not keep the focus's scouts",
            )
            .with_details(json!({"before": before, "after": kept})));
        }
        return Ok(json!({"action": action, "focus": focus, "scout": row.name,
            "scouts": kept, "would_be": after, "changed": false, "confirmed": false}));
    }
    or_discard(|| {
        let save = shown(json!({"type": "SIButton", "under": dialog.path, "limit": 200}))?
            .into_iter()
            .find(|button| button.enabled && button.under("ConfirmButtonVisible"))
            .ok_or_else(|| not_confirmed(FOCUS_DIALOG, "the focus editor has no Confirm button"))?;
        press(&save)?;
        crate::game::career::answer_dialog(true)?;
        if panel_closes(FOCUS_DIALOG, MODAL_TRIES)? {
            Ok(())
        } else {
            Err(not_confirmed(
                FOCUS_DIALOG,
                "the focus editor stayed open after Confirm",
            ))
        }
    })?;
    let saved = saved_scouts(&focus)?;
    if saved != after {
        return Err(
            not_confirmed(FOCUS_DIALOG, "the saved focus does not show the change")
                .with_details(json!({"expected": after, "saved": saved})),
        );
    }
    Ok(
        json!({"action": action, "focus": focus, "scout": row.name, "before": before,
        "scouts": saved, "changed": true, "confirmed": true}),
    )
}

/// Toggle `row` in the open picker, check the selection is `before` plus or minus that scout,
/// and confirm the picker. Returns the selection.
fn toggle_scout(
    picker: &Element,
    before: &[String],
    row: &PickerRow,
    assign: bool,
) -> Result<Vec<String>, ToolError> {
    let reply = bridge::ui_toggle_row(&row.cell, None)?;
    if reply["via"].as_str() != Some(TOGGLED) {
        return Err(not_confirmed(
            SCOUT_PICKER,
            "the plugin did not toggle the row; install the current FmAgent.dll (fm-mcp setup)",
        )
        .with_details(json!({"via": reply["via"]})));
    }
    let mut expected = before.to_vec();
    if assign {
        expected.push(row.name.clone());
    } else {
        expected.retain(|name| name != &row.name);
    }
    let expected = sorted(&expected);
    wait_for(
        SCOUT_PICKER,
        "the toggled row in the picker's selection",
        || Ok((selected_names(&picker_rows(picker)?) == expected).then_some(())),
    )?;
    press_class(&picker.path, PICKER_CONFIRM, SCOUT_PICKER)?;
    if !panel_closes(SCOUT_PICKER, MODAL_TRIES)? {
        return Err(not_confirmed(SCOUT_PICKER, "the scout picker stayed open"));
    }
    Ok(expected)
}

const FOCUS_REMOVE_EVENTS: [&str; 2] = [
    "EventFmxRecruitmentFocusRemove",
    "EventFmxRecruitmentFocusDelete",
];

/// Local `ui_bindings` event lookup helper (independent of `ui::buttons_by_event`): returns
/// buttons whose bound `events` carry an `event_name` matching any entry in `want_events`, plus a
/// second list of buttons tagged `EventToPluginContext` without an `event_name` (older plugin
/// builds) so callers can prefer them during structural fallback.
fn buttons_by_event_from(
    reply: &Value,
    buttons: &[Element],
    want_events: &[&str],
) -> (Vec<Element>, Vec<Element>) {
    let mut exact = Vec::new();
    let mut plugin_ctx = Vec::new();
    let mut dialog_ctx = Vec::new();
    let Some(items) = reply.get("items").and_then(Value::as_array) else {
        return (exact, plugin_ctx);
    };
    for item in items {
        let Some(path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(events) = item.get("events").and_then(Value::as_array) else {
            continue;
        };
        let Some(btn) = buttons.iter().find(|b| b.path == path) else {
            continue;
        };
        let has_exact = events.iter().any(|ev| {
            ev.get("event_name")
                .and_then(Value::as_str)
                .is_some_and(|name| want_events.iter().any(|w| name.eq_ignore_ascii_case(w)))
        });
        if has_exact {
            if !exact.iter().any(|b: &Element| b.path == btn.path) {
                exact.push(btn.clone());
            }
            continue;
        }
        // On FM 27's RecruitmentScoutAssignmentsCard, each focus row's delete button emits
        // `TriggerDialogEventContext` (which opens the native delete confirmation modal).
        let has_dialog_ctx = events
            .iter()
            .any(|ev| ev.get("type").and_then(Value::as_str) == Some("TriggerDialogEventContext"));
        if has_dialog_ctx {
            if !dialog_ctx.iter().any(|b: &Element| b.path == btn.path) {
                dialog_ctx.push(btn.clone());
            }
            continue;
        }
        let has_untyped_plugin_ctx = events.iter().any(|ev| {
            ev.get("type").and_then(Value::as_str) == Some("EventToPluginContext")
                && ev.get("event_name").and_then(Value::as_str).is_none()
        });
        if has_untyped_plugin_ctx && !plugin_ctx.iter().any(|b: &Element| b.path == btn.path) {
            plugin_ctx.push(btn.clone());
        }
    }
    if exact.is_empty() && !dialog_ctx.is_empty() {
        exact = dialog_ctx;
    }
    (exact, plugin_ctx)
}

fn buttons_by_event(
    buttons: &[Element],
    want_events: &[&str],
) -> Result<(Vec<Element>, Vec<Element>), ToolError> {
    if buttons.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut exact = Vec::new();
    let mut plugin_ctx = Vec::new();
    for chunk in buttons.chunks(64) {
        let paths: Vec<String> = chunk.iter().map(|b| b.path.clone()).collect();
        let Some(reply) = bridge::ui_bindings(&paths, false)? else {
            return Ok((Vec::new(), Vec::new()));
        };
        let (chunk_exact, chunk_ctx) = buttons_by_event_from(&reply, chunk, want_events);
        exact.extend(chunk_exact);
        plugin_ctx.extend(chunk_ctx);
    }
    Ok((exact, plugin_ctx))
}

fn is_delete_button_structural(button: &Element) -> bool {
    const HINTS: [&str; 4] = ["remove", "delete", "trash", "bin"];
    let matches_hint = |s: &str| {
        let lower = s.to_lowercase();
        HINTS.iter().any(|h| lower.contains(h))
    };
    button.name.as_deref().is_some_and(matches_hint)
        || button.classes.iter().any(|c| matches_hint(c))
        || button.ancestors.iter().take(3).any(|a| matches_hint(a))
}

#[derive(Clone, Debug)]
struct FocusDeleteRow {
    name: String,
    row_texts: Vec<String>,
    button: Element,
}

fn build_focus_delete_rows(
    root: &str,
    delete_buttons: Vec<Element>,
    texts: &[Element],
) -> Vec<FocusDeleteRow> {
    let root_depth = root.split('/').count();
    let mut rows = Vec::new();
    for btn in delete_buttons {
        let btn_in_left = btn.under("LeftPanel");
        let candidates: Vec<(&Element, String, usize)> = texts
            .iter()
            .filter(|t| !btn.contains(t) && (btn_in_left || !t.under("LeftPanel")))
            .filter_map(|t| {
                let text = plain(t)?;
                let shared = shared_segments(&btn.path, &t.path);
                (shared > root_depth).then_some((t, text, shared))
            })
            .collect();
        let Some(max_shared) = candidates.iter().map(|(_, _, s)| *s).max() else {
            continue;
        };
        let row_els: Vec<(&Element, String)> = candidates
            .into_iter()
            .filter(|(_, _, s)| *s == max_shared)
            .map(|(el, text, _)| (el, text))
            .collect();
        let row_texts: Vec<String> = row_els.iter().map(|(_, t)| t.clone()).collect();
        let preferred_name = row_els
            .iter()
            .find(|(el, text)| {
                matches!(
                    el.name.as_deref(),
                    Some("focus-name" | "title" | "primary-text" | "text")
                ) && !labels::contains_label(text, &["resultado"])
                    && text.parse::<u32>().is_err()
            })
            .or_else(|| {
                row_els.iter().find(|(_, text)| {
                    !labels::contains_label(text, &["resultado"]) && text.parse::<u32>().is_err()
                })
            })
            .or_else(|| row_els.first())
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        if !preferred_name.is_empty() {
            rows.push(FocusDeleteRow {
                name: preferred_name,
                row_texts,
                button: btn,
            });
        }
    }
    rows
}

fn read_assignment_focus_rows(root: &str) -> Result<Vec<FocusDeleteRow>, ToolError> {
    let buttons = shown(json!({ "type": "SIButton", "under": root, "limit": 120 }))?;
    let texts = shown(json!({ "type": "SIText", "under": root, "limit": 200 }))?;
    let (exact_btns, plugin_ctx_btns) = buttons_by_event(&buttons, &FOCUS_REMOVE_EVENTS)?;
    let delete_buttons = if !exact_btns.is_empty() {
        exact_btns
    } else {
        let structural: Vec<Element> = buttons
            .into_iter()
            .filter(|b| b.enabled && is_delete_button_structural(b))
            .collect();
        let preferred: Vec<Element> = structural
            .iter()
            .filter(|b| plugin_ctx_btns.iter().any(|ctx| ctx.path == b.path))
            .cloned()
            .collect();
        if !preferred.is_empty() {
            preferred
        } else {
            structural
        }
    };
    Ok(build_focus_delete_rows(root, delete_buttons, &texts))
}

fn read_assignment_scouts(root: &str) -> Result<Vec<(String, Element)>, ToolError> {
    let texts = shown(json!({ "type": "SIText", "under": root, "limit": 200 }))?;
    let parsed = parse_assignments(&texts);
    let scout_names: Vec<String> = parsed["scouts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s["name"].as_str().map(str::to_string))
        .collect();
    let cells = shown(json!({ "name": "SelectionCell", "under": root, "limit": 80 }))?;
    let mut out = Vec::new();
    for name in scout_names {
        let Some(text_el) = texts.iter().find(|el| {
            el.name.as_deref() == Some("primary-text")
                && plain(el).as_deref() == Some(name.as_str())
        }) else {
            continue;
        };
        let target = cells
            .iter()
            .max_by_key(|cell| shared_segments(&cell.path, &text_el.path))
            .filter(|cell| shared_segments(&cell.path, &text_el.path) > root.split('/').count())
            .cloned()
            .unwrap_or_else(|| text_el.clone());
        out.push((name, target));
    }
    Ok(out)
}

fn match_focus_delete_row(
    rows: &[FocusDeleteRow],
    want_name: Option<&str>,
    want_index: Option<usize>,
) -> Option<usize> {
    if let Some(q) = want_name {
        let ql = q.to_lowercase();
        if let Some(exact) = rows.iter().position(|r| {
            r.name.to_lowercase() == ql || r.row_texts.iter().any(|t| t.to_lowercase() == ql)
        }) {
            return Some(exact);
        }
        return rows.iter().position(|r| {
            r.name.to_lowercase().contains(&ql)
                || r.row_texts.iter().any(|t| t.to_lowercase().contains(&ql))
        });
    }
    want_index.filter(|&idx| idx < rows.len())
}

fn delete_focus(arguments: &Value) -> ToolResult {
    let want_name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_index = arguments
        .get("index")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    if want_name.is_none() && want_index.is_none() {
        return Err(ToolError::invalid(
            "name or index is required for action=delete",
            "Pass the focus name or 0-based active focus index from game_scouting_read.",
        ));
    }
    let want_scout = arguments
        .get("scout")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let root = open_scouting_panel(ASSIGNMENTS_CARD, &ASSIGNMENTS_ENTRY)?;
    let scouts = read_assignment_scouts(&root)?;

    let mut matched_scout: Option<String> = None;
    let mut matched_row: Option<FocusDeleteRow> = None;

    if let Some(sq) = want_scout {
        let sql = sq.to_lowercase();
        let Some((scout_name, scout_el)) = scouts
            .iter()
            .find(|(n, _)| n.to_lowercase() == sql)
            .or_else(|| scouts.iter().find(|(n, _)| n.to_lowercase().contains(&sql)))
        else {
            let names: Vec<&str> = scouts.iter().map(|(n, _)| n.as_str()).collect();
            return Err(ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!("no scout matching {sq:?} found on {ASSIGNMENTS_CARD}"),
                "Call game_scouting_read with section: assignments to see available scouts.",
            )
            .with_details(json!({ "scouts": names })));
        };
        let initial_rows = read_assignment_focus_rows(&root)?;
        if scouts.len() == 1
            && let Some(idx) = match_focus_delete_row(&initial_rows, want_name, want_index)
        {
            matched_scout = Some(scout_name.clone());
            matched_row = Some(initial_rows[idx].clone());
        } else {
            press(scout_el)?;
            pause();
            let rows = read_assignment_focus_rows(&root)?;
            if let Some(idx) = match_focus_delete_row(&rows, want_name, want_index) {
                matched_scout = Some(scout_name.clone());
                matched_row = Some(rows[idx].clone());
            }
        }
    } else {
        let initial_rows = read_assignment_focus_rows(&root)?;
        if let Some(idx) = match_focus_delete_row(&initial_rows, want_name, want_index) {
            matched_scout = scouts.first().map(|(n, _)| n.clone());
            matched_row = Some(initial_rows[idx].clone());
        } else {
            for (scout_name, scout_el) in &scouts {
                press(scout_el)?;
                pause();
                let rows = read_assignment_focus_rows(&root)?;
                if let Some(idx) = match_focus_delete_row(&rows, want_name, want_index) {
                    matched_scout = Some(scout_name.clone());
                    matched_row = Some(rows[idx].clone());
                    break;
                }
            }
        }
    }

    let Some(row) = matched_row else {
        let target_desc = want_name
            .map(|n| format!("{n:?}"))
            .unwrap_or_else(|| format!("index {}", want_index.unwrap()));
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!(
                "no active recruitment focus matching {target_desc} found on {ASSIGNMENTS_CARD}"
            ),
            "Call game_scouting_read (section: focuses or assignments) to see active focuses and assigned scouts.",
        ));
    };

    if !confirm {
        return Ok(json!({
            "deleted": false,
            "confirmed": false,
            "action": "delete",
            "scout": matched_scout,
            "focus": row.name,
            "button_enabled": row.button.enabled,
            "note": "Dry run: pass apply: true to delete this recruitment focus permanently for every scout.",
        }));
    }

    if !row.button.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the delete button for recruitment focus {:?} is disabled",
                row.name
            ),
            "Only active focuses with an enabled remove button can be deleted.",
        ));
    }

    press(&row.button)?;
    let (dialog_title, dialog_message, dialog_confirmed) =
        crate::game::club::wait_for_modal_and_handle(true)?;
    let target_name = row.name.clone();
    let (mut gone, _) = read_until(
        MENU_TRIES,
        || {
            if !panel_open(ASSIGNMENTS_CARD)? {
                return Ok(false);
            }
            let rows = read_assignment_focus_rows(&root)?;
            Ok(rows
                .iter()
                .any(|r| r.name.eq_ignore_ascii_case(&target_name)))
        },
        |still_present| !*still_present,
    )?;
    if !gone && dialog_confirmed {
        // FM 27's RecruitmentScoutAssignmentsCard can keep a stale row until the next tick when
        // deleting a focus created on the same day while 2+ focuses exist, even after the focus
        // has already left the authoritative active focuses list on RecruitmentFocusTool.
        if let Ok(focus_root) = open_scouting_panel(FOCUS_TOOL, &FOCUS_ENTRY) {
            pause();
            if let Ok(texts) = read_texts(&focus_root) {
                let parsed = parse_focuses(&texts);
                let still_active = parsed["focuses"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|f| f["name"].as_str())
                    .any(|n| n.eq_ignore_ascii_case(&target_name));
                if !still_active {
                    gone = true;
                }
            }
        }
    }
    if !gone {
        return Err(not_confirmed(
            ASSIGNMENTS_CARD,
            format!(
                "pressed delete for recruitment focus {target_name:?} but it still appears on {ASSIGNMENTS_CARD}"
            ),
        ));
    }

    Ok(json!({
        "deleted": true,
        "confirmed": true,
        "action": "delete",
        "scout": matched_scout,
        "focus": target_name,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_confirmed": dialog_confirmed,
    }))
}

/// The `game_scouting_focus_manage` tool: create a new recruitment focus via
/// `RecruitmentFocusTool` -> `RecruitmentFocusDialogStepOne` (position, name, priority, confirm),
/// complete/archive an existing focus, edit/rename it, assign/unassign scouts, or permanently
/// delete a focus via `RecruitmentScoutAssignmentsCard`.
pub fn scouting_focus_manage(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(str::to_lowercase)
        .ok_or_else(|| {
            ToolError::invalid(
                "action is required",
                "Pass action as \"create\", \"complete\", \"edit\", \"delete\", \"assign_scout\" or \"unassign_scout\".",
            )
        })?;
    if action == "edit" {
        return edit_focus(arguments);
    }
    if action == "delete" {
        return delete_focus(arguments);
    }
    if action == "assign_scout" || action == "unassign_scout" {
        return assign_scout(arguments, action == "assign_scout");
    }
    if action != "create" && action != "complete" {
        return Err(ToolError::invalid(
            format!("unknown action {action:?}"),
            "Pass action as \"create\", \"complete\", \"edit\", \"delete\", \"assign_scout\" or \"unassign_scout\".",
        ));
    }

    if action == "create" {
        let name = arguments
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let priority = arguments
            .get("priority")
            .and_then(Value::as_str)
            .map(str::trim)
            .map(str::to_lowercase);
        if let Some(ref p) = priority {
            if !matches!(p.as_str(), "top" | "standard" | "ongoing") {
                return Err(ToolError::invalid(
                    format!("unknown priority {p:?}"),
                    "Pass priority as \"top\", \"standard\" or \"ongoing\".",
                ));
            }
        }
        let positions: Vec<String> = arguments
            .get("positions")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_uppercase())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let root = open_scouting_panel(FOCUS_TOOL, &FOCUS_ENTRY)?;
        let before = parse_focuses(&read_texts(&root)?);
        let count_before = before["count"].as_u64().unwrap_or(0);
        let create_wrap = wait_for(FOCUS_TOOL, "Create Focus button showing", || {
            for btn_name in CREATE_FOCUS_BTNS {
                if let Some(el) = find(json!({ "name": btn_name, "under": root, "limit": 5 }))?
                    .into_iter()
                    .find(|el| el.shown)
                {
                    return Ok(Some(el));
                }
            }
            Ok(None)
        })?;
        let create_btn =
            shown(json!({ "type": "SIButton", "under": create_wrap.path, "limit": 5 }))?
                .into_iter()
                .next()
                .unwrap_or(create_wrap);
        press(&create_btn)?;
        wait_for_panel(FOCUS_DIALOG, FOCUS_DIALOG)?;
        pause();

        let dialog = find(json!({ "name": FOCUS_DIALOG, "limit": 3 }))?
            .into_iter()
            .next()
            .ok_or_else(|| {
                not_confirmed(FOCUS_DIALOG, "RecruitmentFocusDialogStepOne not found")
            })?;

        // Step 1: select requested positions on ip-TacticsPanel (if any).
        let mut selected_positions = Vec::new();
        if !positions.is_empty() {
            // Uncheck "Any position" (`CheckboxDefault` under `any-position-tactic-selector`) if checked.
            if let Some(cb) = find(json!({
                "name": "CheckboxDefault",
                "under": dialog.path,
                "limit": 5,
            }))?
            .into_iter()
            .find(|el| el.shown && el.under("any-position-tactic-selector"))
            {
                if cb.value.as_deref() == Some("true") {
                    press(&cb)?;
                    pause();
                }
            }
            let btns = shown(json!({ "type": "SIButton", "under": dialog.path, "limit": 80 }))?;
            for pos in &positions {
                if let Some(btn) = btns
                    .iter()
                    .find(|b| b.enabled && b.under(IP_TACTICS_PANEL) && b.under(pos))
                {
                    press(btn)?;
                    selected_positions.push(pos.clone());
                }
            }
        }

        // Advance to Step 2 via NextButton.
        let next_btn = wait_for(FOCUS_DIALOG, "NextButton showing on step 1", || {
            Ok(
                shown(json!({ "type": "SIButton", "under": dialog.path, "limit": 80 }))?
                    .into_iter()
                    .find(|b| b.under("NextButton")),
            )
        })?;
        press(&next_btn)?;

        // Wait for Step 2 Confirm button to appear.
        let confirm_btn = wait_for(
            FOCUS_DIALOG,
            "ConfirmButtonVisible showing on step 2",
            || {
                Ok(
                    shown(json!({ "type": "SIButton", "under": dialog.path, "limit": 80 }))?
                        .into_iter()
                        .find(|b| b.under("ConfirmButtonVisible")),
                )
            },
        )?;

        // Set focus name if requested.
        if let Some(focus_name) = name {
            if let Some(field) =
                shown(json!({ "type": "TextField", "under": dialog.path, "limit": 10 }))?
                    .into_iter()
                    .next()
            {
                let truncated: String = focus_name.chars().take(25).collect();
                bridge::ui_set_value(&field.path, json!(truncated))?;
            }
        }

        // Set priority tab if requested.
        if let Some(ref p) = priority {
            let tab_name = match p.as_str() {
                "top" => "Priority-Tab",
                "standard" => "Standard-Tab",
                "ongoing" => "Ongoing-Tab",
                _ => "Standard-Tab",
            };
            if let Some(tab) = shown(json!({ "name": tab_name, "under": dialog.path, "limit": 5 }))?
                .into_iter()
                .next()
            {
                press(&tab)?;
            }
        }

        press(&confirm_btn)?;
        pause();
        let dialog_confirmed = confirm_modal_if_open()?;
        if !panel_closes(FOCUS_DIALOG, MODAL_TRIES)? {
            return Err(not_confirmed(
                FOCUS_DIALOG,
                "focus creation dialog did not close after confirmation",
            ));
        }
        let expected_name_lower =
            name.map(|n| n.chars().take(25).collect::<String>().to_lowercase());
        let focus_appeared = |parsed: &Value| {
            let after_count = parsed["count"].as_u64().unwrap_or(0);
            if after_count > count_before {
                return true;
            }
            if let Some(ref want) = expected_name_lower
                && parsed["focuses"].as_array().is_some_and(|arr| {
                    arr.iter().any(|f| {
                        f["name"]
                            .as_str()
                            .is_some_and(|n| n.to_lowercase() == *want)
                    })
                })
            {
                return true;
            }
            false
        };
        let (appeared, after) = if count_before > 0 || dialog_confirmed || name.is_some() {
            read_until(
                READ_BACK_TRIES,
                || Ok(parse_focuses(&read_texts(&root)?)),
                focus_appeared,
            )?
        } else {
            let parsed = parse_focuses(&read_texts(&root)?);
            (true, parsed)
        };
        if !appeared {
            return Err(not_confirmed(
                FOCUS_TOOL,
                format!(
                    "focus creation was not reflected in active focuses (count remained {} -> {})",
                    count_before,
                    after["count"].as_u64().unwrap_or(0)
                ),
            ));
        }
        return Ok(json!({
            "action": "create",
            "confirmed": true,
            "dialog_confirmed": dialog_confirmed,
            "name": name,
            "positions": selected_positions,
            "priority": priority,
            "count_before": count_before,
            "focuses_after": after["focuses"],
            "count_after": after["count"],
        }));
    }

    // action == "complete"
    let want_name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_index = arguments
        .get("index")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    if want_name.is_none() && want_index.is_none() {
        return Err(ToolError::invalid(
            "name or index is required for action=complete",
            "Pass the focus name or 0-based index from game_scouting_read.",
        ));
    }

    let root = open_scouting_panel(FOCUS_TOOL, &FOCUS_ENTRY)?;
    let before = parse_focuses(&read_texts(&root)?);
    let focuses = before["focuses"].as_array().cloned().unwrap_or_default();
    let target_idx = if let Some(idx) = want_index {
        if idx >= focuses.len() {
            return Err(ToolError::invalid(
                format!("focus index {idx} out of range (0..{})", focuses.len()),
                "Call game_scouting_read to see active focuses.",
            ));
        }
        idx
    } else {
        let q = want_name.unwrap().to_lowercase();
        focuses
            .iter()
            .position(|f| {
                f["name"]
                    .as_str()
                    .is_some_and(|n| n.to_lowercase() == q || n.to_lowercase().contains(&q))
            })
            .ok_or_else(|| {
                ToolError::invalid(
                    format!("no active focus matching {:?}", want_name.unwrap()),
                    "Call game_scouting_read to see active focuses.",
                )
            })?
    };

    let matched_name = focuses[target_idx]["name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let complete_wraps: Vec<Element> =
        find(json!({ "name": COMPLETE_FOCUS_BTN, "under": root, "limit": 30 }))?
            .into_iter()
            .filter(|el| el.shown)
            .collect();
    let wrap = complete_wraps.get(target_idx).ok_or_else(|| {
        not_confirmed(
            FOCUS_TOOL,
            format!("no complete-focus-button found at index {target_idx}"),
        )
    })?;
    let btn = shown(json!({ "type": "SIButton", "under": wrap.path, "limit": 5 }))?
        .into_iter()
        .next()
        .unwrap_or_else(|| wrap.clone());
    let count_before = before["count"].as_u64().unwrap_or(focuses.len() as u64);
    press(&btn)?;
    pause();
    let dialog_confirmed = confirm_modal_if_open()?;
    let (decreased, after) = read_until(
        READ_BACK_TRIES,
        || Ok(parse_focuses(&read_texts(&root)?)),
        |parsed| parsed["count"].as_u64().unwrap_or(count_before) < count_before,
    )?;
    if !decreased {
        return Err(not_confirmed(
            FOCUS_TOOL,
            format!(
                "focus completion was not reflected in active focuses (count remained {} -> {})",
                count_before,
                after["count"].as_u64().unwrap_or(count_before)
            ),
        ));
    }
    Ok(json!({
        "action": "complete",
        "confirmed": true,
        "dialog_confirmed": dialog_confirmed,
        "focus": matched_name,
        "count_before": count_before,
        "count_after": after["count"],
        "focuses_after": after["focuses"],
    }))
}

const PLANNER_REPORT: &str = "RecruitmentSquadPlannerReport";
/// Mapped `label_ids.rs` keys used only as older-bridge fallbacks when `open_by_event` returns false.
const PLANNER_TAB: [&str; 1] = ["planeador"];
const PLANNER_ENTRY: [&str; 1] = ["planificador do plantel"];
/// Three season tabs (`SIButton`s) under `TabButtons` -> `Left` on `RecruitmentSquadPlannerReport`:
/// current (0), next (1), following (2).
const PLANNER_SEASON_TAB_COUNT: usize = 3;

/// Pick the requested season tab (0 = current, 1 = next, 2 = following) on
/// `RecruitmentSquadPlannerReport`: structurally via the 3 `SIButton`s under `TabButtons` and
/// `Left` (distinct from the 3 `PitchColumn` view tabs), with mapped `label_ids.rs` fallback.
fn pick_planner_season_tab<'a>(
    buttons: &'a [Element],
    texts: &'a [Element],
    season_idx: usize,
    fallback_key: &[&str],
) -> Option<&'a Element> {
    let left_buttons: Vec<&Element> = buttons
        .iter()
        .filter(|el| el.under("TabButtons") && el.under("Left"))
        .collect();
    if left_buttons.len() == PLANNER_SEASON_TAB_COUNT {
        return left_buttons.get(season_idx).copied();
    }
    texts.iter().find(|el| {
        el.under("TabButtons")
            && plain(el)
                .as_deref()
                .is_some_and(|s| matches_any(s, fallback_key))
    })
}

/// The `game_squad_planner_read` tool: open `RecruitmentSquadPlannerReport` (`RecruitmentScreen`
/// -> Squad Planner), optionally switch season (`current`, `next`, `following`), read every pitch
/// position and its ability rating, and if `position` (e.g. `"GR"`, `"PL (C)"`, `"M (C)"`) is
/// provided, click it and read its ranked players list.
pub fn squad_planner_read(arguments: &Value) -> ToolResult {
    let season = arguments
        .get("season")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(str::to_lowercase)
        .unwrap_or_else(|| "current".to_string());
    let (season_idx, season_key): (usize, &[&str]) = match season.as_str() {
        "current" => (0, &["época actual"]),
        "next" => (1, &["próxima época"]),
        "following" => (2, &["época seguinte"]),
        other => {
            return Err(ToolError::invalid(
                format!("unknown season {other:?}"),
                "Pass season as \"current\", \"next\" or \"following\".",
            ));
        }
    };
    let want_position = arguments
        .get("position")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if !panel_open(PLANNER_REPORT)? && !open_by_event(RECRUITMENT_SCREEN, PLANNER_REPORT)? {
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(PLANNER_REPORT, RECRUITMENT_SCREEN)?;
        pause();
        let tab = wait_for(PLANNER_REPORT, "Planeador tab on RecruitmentScreen", || {
            Ok(shown_labelled(json!({ "type": "SIText" }), &PLANNER_TAB)?
                .into_iter()
                .find(|el| el.under(SECONDARY_TABS)))
        })?;
        press(&tab)?;
        let entry = wait_for(PLANNER_REPORT, "Planificador do Plantel menu entry", || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            let level = format!("{}/{}", menu.path, menu.children.saturating_sub(1));
            Ok(
                shown(json!({ "type": "SIText", "under": level, "limit": 20 }))?
                    .into_iter()
                    .find(|el| {
                        el.name.as_deref() == Some("NavEntry")
                            && plain(el)
                                .as_deref()
                                .is_some_and(|s| matches_any(s, &PLANNER_ENTRY))
                    }),
            )
        })?;
        press(&entry)?;
        wait_for_panel(PLANNER_REPORT, PLANNER_REPORT)?;
        pause();
    }

    let root = find(json!({ "name": PLANNER_REPORT, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(PLANNER_REPORT, "RecruitmentSquadPlannerReport not found"))?;

    // Switch season tab structurally via `TabButtons` under `Left` (0..=2).
    let buttons = shown(json!({ "type": "SIButton", "under": root, "limit": 40 }))?;
    let season_tab =
        if let Some(hit) = pick_planner_season_tab(&buttons, &[], season_idx, season_key) {
            Some(hit.clone())
        } else {
            let texts = shown(json!({ "type": "SIText", "under": root, "limit": 40 }))?;
            pick_planner_season_tab(&buttons, &texts, season_idx, season_key).cloned()
        };
    if let Some(tab_el) = season_tab {
        press(&tab_el)?;
        pause();
    }

    let all_texts = wait_for(PLANNER_REPORT, "squad planner positions binding", || {
        let t = shown(json!({ "type": "SIText", "under": root, "limit": 160 }))?;
        if t.iter()
            .any(|el| matches!(el.name.as_deref(), Some("position-text" | "PositionText")))
        {
            Ok(Some(t))
        } else {
            Ok(None)
        }
    })?;
    let mut positions: Vec<Value> = Vec::new();
    let mut pos_els: Vec<(String, Element)> = Vec::new();
    let mut last_pos: Option<String> = None;

    for el in &all_texts {
        let Some(text) = plain(el) else {
            continue;
        };
        if matches!(el.name.as_deref(), Some("position-text" | "PositionText")) {
            if let Some(prev) = last_pos.take() {
                positions.push(json!({ "position": prev, "ability": null }));
            }
            last_pos = Some(text.clone());
            pos_els.push((text, el.clone()));
        } else if el.name.as_deref() == Some("ability-text") {
            if let Some(p) = last_pos.take() {
                positions.push(json!({ "position": p, "ability": text }));
            }
        }
    }
    if let Some(prev) = last_pos.take() {
        positions.push(json!({ "position": prev, "ability": null }));
    }

    let mut ranked_players: Option<Vec<String>> = None;
    let mut selected_position: Option<String> = None;
    if let Some(pos_q) = want_position {
        let q = pos_q.to_lowercase();
        if let Some((pos_name, pos_el)) = pos_els
            .into_iter()
            .find(|(p, _)| p.to_lowercase() == q || p.to_lowercase().contains(&q))
        {
            press(&pos_el)?;
            // The ranked list binds over a few frames after the position is chosen.
            let p_texts = poll_for(MENU_TRIES, || {
                let texts = shown(json!({ "name": "primary-text", "under": root, "limit": 80 }))?;
                Ok(texts
                    .iter()
                    .any(|el| el.under("DragObject"))
                    .then_some(texts))
            })?
            .unwrap_or_default();
            let names: Vec<String> = p_texts
                .into_iter()
                .filter(|el| {
                    el.under("DragObject")
                        && el.text.as_deref().is_some_and(|t| t.contains("link=\"0\""))
                })
                .filter_map(|el| plain(&el))
                .collect();
            selected_position = Some(pos_name);
            ranked_players = Some(names);
        }
    }

    Ok(json!({
        "season": season,
        "positions_count": positions.len(),
        "positions": positions,
        "selected_position": selected_position,
        "ranked_players": ranked_players,
    }))
}

fn read_planner_rows(root: &str) -> Result<Vec<(String, String)>, ToolError> {
    let drag_rows = find(json!({ "name": "DragObject", "under": root, "limit": 40 }))?;
    let mut out = Vec::new();
    for row in drag_rows {
        if !row.shown {
            continue;
        }
        let name = shown(json!({ "name": "primary-text", "under": row.path, "limit": 10 }))?
            .into_iter()
            .find(|el| el.text.as_deref().is_some_and(|t| t.contains("link=\"0\"")))
            .and_then(|el| plain(&el));
        if let Some(n) = name {
            out.push((n, row.path));
        }
    }
    Ok(out)
}

fn planner_add(root: &str, player: &str, branch: &[Value]) -> Result<(), ToolError> {
    use crate::game::club::dropdown_rows_under;
    let add = shown(json!({"type": "SIText", "under": root, "limit": 160}))?
        .into_iter()
        .find(|element| {
            element.enabled
                && element.under("AddPlayerDropdown-dropdown-base-regular-trailing-icon-label")
        })
        .ok_or_else(|| not_confirmed(PLANNER_REPORT, "Add Player dropdown is not available"))?;
    press(&add)?;
    for (depth, index) in branch.iter().enumerate() {
        let menu = planner_menu(depth + 1)?;
        let rows = dropdown_rows_under(&menu)?;
        let index = index.as_u64().unwrap() as usize;
        let child = rows
            .get(index)
            .and_then(|(_, _, child)| child.as_ref())
            .ok_or_else(|| planner_menu_choices(depth, &rows))?;
        press(child)?;
    }
    let menu = planner_menu(branch.len() + 1)?;
    let rows = dropdown_rows_under(&menu)?;
    let mut matching = rows.iter().filter(|(label, _, child)| {
        let name = label
            .split_once(" - ")
            .map_or(label.as_str(), |(_, name)| name);
        child.is_none() && name.to_lowercase() == player.to_lowercase()
    });
    let row = matching
        .next()
        .filter(|_| matching.next().is_none())
        .ok_or_else(|| planner_menu_choices(branch.len(), &rows))?;
    press(&row.1)?;
    Ok(())
}

fn planner_menu(children: usize) -> Result<String, ToolError> {
    wait_for(PLANNER_REPORT, "the expected Add Player menu", || {
        Ok(shown(json!({"name": MENU, "limit": 8}))?
            .into_iter()
            .find(|menu| menu.children as usize == children)
            .map(|menu| format!("{}/{}", menu.path, children - 1)))
    })
}

fn planner_menu_choices(depth: usize, rows: &[(String, Element, Option<Element>)]) -> ToolError {
    ToolError::invalid(
        "the requested player or submenu was not found uniquely",
        "Use an exact player name and append the index of its submenu to add_branch.",
    )
    .with_details(json!({"depth": depth,
            "options": rows.iter().enumerate().map(|(index, (label, _, child))|
                json!({"index": index, "label": label, "submenu": child.is_some()}))
                .collect::<Vec<_>>()}))
}

/// The `game_squad_planner_edit` tool: open `RecruitmentSquadPlannerReport`, select `season` and
/// `position`, and reorder (`move_up`/`move_down`) or `remove` `player` in that position's depth
/// chart, then read back the updated ranked list.
pub fn squad_planner_edit(arguments: &Value) -> ToolResult {
    let season = arguments
        .get("season")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("current");
    let position = arguments
        .get("position")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "position is required",
                "Pass a position code from game_squad_planner_read (e.g. GR, D (C), PL (C)).",
            )
        })?;
    let player_q = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player is required",
                "Pass a player name from that position's ranked_players list.",
            )
        })?;
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "action is required",
                "Pass one of: move_up, move_down, remove.",
            )
        })?;

    // Reuse squad_planner_read to open the panel, switch season, and click the position.
    // A previous discovery call can leave a nested dropdown open. Reopen the planner from
    // the Portal so each branch index is resolved against a fresh menu.
    if action.eq_ignore_ascii_case("add")
        && shown(json!({"name": MENU, "limit": 8}))?
            .iter()
            .any(|menu| menu.children > 0)
    {
        bridge::open_tab(Some("PortalScreen"))?;
        wait_for_panel(PLANNER_REPORT, "PortalScreen")?;
    }
    let selection = squad_planner_read(&json!({
        "season": season,
        "position": position,
    }))?;
    if selection["selected_position"].is_null() {
        return Err(ToolError::invalid(
            format!("planner position {position:?} was not found"),
            "Read positions with game_squad_planner_read.",
        ));
    }

    let root = find(json!({ "name": PLANNER_REPORT, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(PLANNER_REPORT, "RecruitmentSquadPlannerReport not found"))?;

    let before_rows = read_planner_rows(&root)?;
    let before: Vec<String> = before_rows.iter().map(|(n, _)| n.clone()).collect();

    if action.eq_ignore_ascii_case("add") {
        let exact = |name: &str| name.to_lowercase() == player_q.to_lowercase();
        let already_ranked = before.iter().any(|name| exact(name));
        let after = if already_ranked {
            before.clone()
        } else {
            let branch = arguments["add_branch"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            planner_add(&root, player_q, branch)?;
            wait_for(
                PLANNER_REPORT,
                "the requested player added to the ranked list",
                || {
                    let after: Vec<_> = read_planner_rows(&root)?
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect();
                    Ok(after.iter().any(|name| exact(name)).then_some(after))
                },
            )?
        };
        return Ok(json!({"changed": !already_ranked, "season": season,
            "position": selection["selected_position"], "player": player_q, "action": "add",
            "before": before, "ranked_players": after}));
    }

    let ql = player_q.to_lowercase();
    let Some((matched_player, row_path)) = before_rows
        .iter()
        .find(|(n, _)| n.to_lowercase().contains(&ql))
        .cloned()
    else {
        return Err(ToolError::invalid(
            format!("no ranked player matching {player_q:?} at {position}"),
            format!("Ranked players: {}", before.join(", ")),
        ));
    };

    let row_btns = shown(json!({ "type": "SIButton", "under": row_path, "limit": 15 }))?;
    let btn = match action.to_lowercase().as_str() {
        "move_up" | "up" => row_btns
            .into_iter()
            .find(|b| b.enabled && b.under("upenabled")),
        "move_down" | "down" => row_btns
            .into_iter()
            .find(|b| b.enabled && b.under("downenabled")),
        "remove" => row_btns.into_iter().find(|b| {
            b.enabled
                && !b.under("upenabled")
                && !b.under("downenabled")
                && !b.under("pc-button")
                && !b.under("te-gauge")
        }),
        other => {
            return Err(ToolError::invalid(
                format!("unknown squad planner action {other:?}"),
                "Pass one of: move_up, move_down, remove.",
            ));
        }
    }
    .ok_or_else(|| {
        not_confirmed(
            PLANNER_REPORT,
            format!("button for {action} not enabled/found on {matched_player}'s row"),
        )
    })?;

    press(&btn)?;

    let (_, after) = read_until(
        READ_BACK_TRIES,
        || {
            Ok(read_planner_rows(&root)?
                .into_iter()
                .map(|(n, _)| n)
                .collect::<Vec<String>>())
        },
        |after| *after != before,
    )?;

    Ok(json!({
        "changed": after != before,
        "season": season,
        "position": position,
        "player": matched_player,
        "action": action,
        "before": before,
        "ranked_players": after,
    }))
}

const AGENT_OFFERS_CARD: &str = "RecruitmentAgentOffersCard";
const AGENT_OFFERS_ENTRY: [&str; 2] = ["Ofertas de agentes", "Agent Offers"];

fn dismiss_tutorial_dialog() -> Result<(), ToolError> {
    if !panel_open("TutorialDialog")? {
        return Ok(());
    }
    if let Some(btn) = shown(json!({ "name": "EndTutorialButton", "limit": 5 }))?
        .into_iter()
        .find(|b| b.enabled)
    {
        press(&btn)?;
        let _ = poll_for(MENU_TRIES, || {
            Ok((!panel_open("TutorialDialog")?).then_some(()))
        });
    }
    Ok(())
}

#[derive(Clone, Debug)]
struct AgentOfferRow {
    index: usize,
    player: String,
    position: Option<String>,
    club: Option<String>,
    rating: Option<String>,
    rating_label: Option<String>,
    estimated_value: Option<String>,
    estimated_wage: Option<String>,
    status: Option<String>,
    scouting_knowledge: Option<String>,
    dismiss_button: Option<Element>,
}

impl AgentOfferRow {
    fn to_json(&self) -> Value {
        json!({
            "index": self.index,
            "player": self.player,
            "position": self.position,
            "club": self.club,
            "rating": self.rating,
            "rating_label": self.rating_label,
            "estimated_value": self.estimated_value,
            "estimated_wage": self.estimated_wage,
            "status": self.status,
            "scouting_knowledge": self.scouting_knowledge,
            "can_dismiss": self.dismiss_button.as_ref().is_some_and(|b| b.enabled),
        })
    }
}

fn open_agent_offers_card() -> Result<String, ToolError> {
    if !crate::game::secondary_tabs::open_by_event(RECRUITMENT_SCREEN, AGENT_OFFERS_CARD)? {
        let root = open_scouting_panel(AGENT_OFFERS_CARD, &AGENT_OFFERS_ENTRY)?;
        dismiss_tutorial_dialog()?;
        return Ok(root);
    }
    dismiss_tutorial_dialog()?;
    let card = wait_for(
        AGENT_OFFERS_CARD,
        "RecruitmentAgentOffersCard showing",
        || {
            Ok(find(json!({ "name": AGENT_OFFERS_CARD, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown))
        },
    )?;
    Ok(card.path)
}

fn read_agent_offer_rows(card_root: &str) -> Result<Vec<AgentOfferRow>, ToolError> {
    let items = shown(json!({ "name": "FullScreenItem", "under": card_root, "limit": 40 }))?;
    let mut offers = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let txts = shown(json!({ "type": "SIText", "under": item.path, "limit": 30 }))?;
        let player = txts
            .iter()
            .find(|t| {
                t.under("player-name-button-template") && t.name.as_deref() == Some("primary-text")
            })
            .and_then(plain);
        let Some(player) = player else { continue };
        let club = txts
            .iter()
            .find(|t| t.under("CellButton") && t.name.as_deref() == Some("primary-text"))
            .and_then(plain);
        let position = txts
            .iter()
            .find(|t| {
                t.name.is_none()
                    && !t.under("status-frame")
                    && !t.under("transfer-value-frame")
                    && !t.under("estimated-wage-frame")
                    && !t.under("knowledge-frame")
                    && t.under("FullScreen")
                    && plain(t).is_some_and(|p| p != player && Some(&p) != club.as_ref())
            })
            .and_then(plain);
        let rating = txts
            .iter()
            .find(|t| {
                t.name.as_deref() == Some("text")
                    && t.under("FullScreen")
                    && !t.under("estimated-wage-frame")
                    && plain(t).is_some_and(|p| p.parse::<u32>().is_ok())
            })
            .and_then(plain);
        let rating_label = txts
            .iter()
            .find(|t| {
                t.name.is_none()
                    && t.under("FullScreen")
                    && !t.under("status-frame")
                    && !t.under("transfer-value-frame")
                    && !t.under("estimated-wage-frame")
                    && !t.under("knowledge-frame")
                    && plain(t).is_some_and(|p| {
                        p != player
                            && Some(&p) != position.as_ref()
                            && Some(&p) != club.as_ref()
                            && Some(&p) != rating.as_ref()
                    })
            })
            .and_then(plain);
        let estimated_value = txts
            .iter()
            .find(|t| {
                t.under("transfer-value-frame")
                    && t.name.as_deref() != Some("transfer-value-title-text")
            })
            .and_then(plain);
        let estimated_wage = txts
            .iter()
            .find(|t| {
                t.under("estimated-wage-frame")
                    && t.name.as_deref() != Some("estimated-wage-title-text")
            })
            .and_then(plain);
        let status = txts
            .iter()
            .find(|t| t.under("status-frame") && t.name.as_deref() != Some("status-title-text"))
            .and_then(plain);
        let scouting_knowledge = txts
            .iter()
            .find(|t| t.name.as_deref() == Some("scoutknowledge"))
            .and_then(plain);
        let dismiss_button = shown(json!({
            "name": "button-secondary-leading-icon",
            "under": item.path,
            "limit": 4
        }))?
        .into_iter()
        .next();
        offers.push(AgentOfferRow {
            index,
            player,
            position,
            club,
            rating,
            rating_label,
            estimated_value,
            estimated_wage,
            status,
            scouting_knowledge,
            dismiss_button,
        });
    }
    Ok(offers)
}

/// The `game_agent_offers_read` tool: open `RecruitmentAgentOffersCard` and list all live
/// agent/intermediary player offers (player, position, club, rating, estimated value, wage,
/// status, scouting knowledge).
pub fn agent_offers_read(_arguments: &Value) -> ToolResult {
    let card_root = open_agent_offers_card()?;
    pause();
    let offers = read_agent_offer_rows(&card_root)?;
    let discard_all_enabled =
        shown(json!({ "type": "SIButton", "under": card_root, "limit": 40 }))?
            .into_iter()
            .find(|b| b.under("discard-all-button"))
            .is_some_and(|b| b.enabled);
    Ok(json!({
        "count": offers.len(),
        "discard_all_enabled": discard_all_enabled,
        "offers": offers.iter().map(AgentOfferRow::to_json).collect::<Vec<_>>(),
    }))
}

/// The `game_agent_offers_manage` tool: dismiss one agent offer (by `player` name or 0-based
/// `index`) or `dismiss_all` on `RecruitmentAgentOffersCard`, with dry-run preview when `apply`
/// is false.
pub fn agent_offers_manage(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("dismiss");
    if !matches!(action, "dismiss" | "dismiss_all") {
        return Err(ToolError::invalid(
            format!("unknown agent_offers_manage action {action:?}"),
            "Pass action as \"dismiss\" or \"dismiss_all\".",
        ));
    }
    let want_player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_index = arguments
        .get("index")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if action == "dismiss" && want_player.is_none() && want_index.is_none() {
        return Err(ToolError::invalid(
            "player or index is required for action=\"dismiss\"",
            "Pass player name or 0-based index from game_agent_offers_read.",
        ));
    }

    let card_root = open_agent_offers_card()?;
    pause();
    let offers = read_agent_offer_rows(&card_root)?;

    if action == "dismiss_all" {
        let discard_btn = shown(json!({ "type": "SIButton", "under": card_root, "limit": 40 }))?
            .into_iter()
            .find(|b| b.under("discard-all-button"));
        let enabled = discard_btn.as_ref().is_some_and(|b| b.enabled);
        if !confirm {
            return Ok(json!({
                "action": "dismiss_all",
                "confirmed": false,
                "dismissed": false,
                "count_before": offers.len(),
                "button_enabled": enabled,
                "note": "Dry run: pass apply: true to discard all agent offers.",
            }));
        }
        let Some(btn) = discard_btn.filter(|b| b.enabled) else {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "the Discard All button is unavailable or disabled on RecruitmentAgentOffersCard",
                "Dismiss individual offers with action=\"dismiss\" instead.",
            ));
        };
        press(&btn)?;
        let (dialog_title, dialog_message, dialog_confirmed) =
            crate::game::club::wait_for_modal_and_handle(true)?;
        let (_, remaining) = read_until(
            MENU_TRIES,
            || Ok(read_agent_offer_rows(&card_root)?.len()),
            |n| *n < offers.len(),
        )?;
        return Ok(json!({
            "action": "dismiss_all",
            "confirmed": true,
            "dismissed": remaining < offers.len(),
            "count_before": offers.len(),
            "count_after": remaining,
            "dialog_title": dialog_title,
            "dialog_message": dialog_message,
            "dialog_confirmed": dialog_confirmed,
        }));
    }

    let matched = if let Some(q) = want_player {
        let ql = q.to_lowercase();
        offers
            .iter()
            .find(|o| o.player.to_lowercase() == ql)
            .or_else(|| {
                offers
                    .iter()
                    .find(|o| o.player.to_lowercase().contains(&ql))
            })
    } else {
        want_index.and_then(|idx| offers.get(idx))
    };
    let Some(offer) = matched.cloned() else {
        let names: Vec<&str> = offers.iter().map(|o| o.player.as_str()).collect();
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            "no matching agent offer found on RecruitmentAgentOffersCard",
            "Call game_agent_offers_read to see current agent offers.",
        )
        .with_details(json!({ "players": names })));
    };

    if !confirm {
        return Ok(json!({
            "action": "dismiss",
            "confirmed": false,
            "dismissed": false,
            "offer": offer.to_json(),
            "note": "Dry run: pass apply: true to dismiss this agent offer.",
        }));
    }

    let Some(btn) = offer.dismiss_button.as_ref().filter(|b| b.enabled) else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the dismiss button for {:?} is unavailable or disabled",
                offer.player
            ),
            "Inspect game_agent_offers_read to verify can_dismiss is true.",
        ));
    };
    press(btn)?;
    let (dialog_title, dialog_message, dialog_confirmed) =
        crate::game::club::wait_for_modal_and_handle(true)?;
    let target_name = offer.player.clone();
    let (gone, remaining) = read_until(
        MENU_TRIES,
        || {
            let rows = read_agent_offer_rows(&card_root)?;
            Ok((
                rows.iter()
                    .any(|r| r.player.eq_ignore_ascii_case(&target_name)),
                rows.len(),
            ))
        },
        |(present, _)| !*present,
    )?;
    // FM 27 rebinds the remaining FullScreenItem rows asynchronously after a row is removed;
    // wait one tick before reporting count_after so we don't capture a mid-rebind transient count.
    let count_after = if gone {
        pause();
        read_agent_offer_rows(&card_root)
            .map(|rows| rows.len())
            .unwrap_or(remaining.1)
    } else {
        remaining.1
    };

    Ok(json!({
        "action": "dismiss",
        "confirmed": true,
        "dismissed": gone,
        "player": target_name,
        "count_before": offers.len(),
        "count_after": count_after,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_confirmed": dialog_confirmed,
    }))
}

const PLAYER_SEARCH_REPORT: &str = "PlayerSearchReport";

/// The canonical quick-filter names, in the order of the full `quick-filters-dropdown` menu on
/// `PlayerSearchReport` (15 entries, recorded live on a Portuguese-league save, 2026-12-06).
const QUICK_FILTERS: [&str; 15] = [
    "transfer_listed",
    "loan_listed",
    "no_work_permit",
    "expired_contract",
    "expiring_contract",
    "homegrown",
    "eu",
    "non_eu",
    "unhappy",
    "two_footed",
    "goalkeepers",
    "defenders",
    "midfielders",
    "forwards",
    "all",
];
/// Entries every league's menu opens with (`transfer_listed`, `loan_listed`).
const QUICK_FILTER_HEAD: usize = 2;
/// Slots counted from the end (`unhappy` onwards), including the final slot that must
/// **not** be pressed for `all`: it can be a knowledge threshold instead (#238).
const QUICK_FILTER_TAIL: usize = 7;
/// The menu without the EU entries (England after Brexit, live 2026-12-09, #178).
const QUICK_FILTERS_WITHOUT_EU: usize = 13;

/// The canonical name of a `quick_filter` argument, or `None` when it names no filter.
fn quick_filter_canonical(name: &str) -> Option<&'static str> {
    let canonical = match name.trim().to_lowercase().as_str() {
        "transfer_listed" | "transfer" => "transfer_listed",
        "loan_listed" | "loan" => "loan_listed",
        "no_work_permit" => "no_work_permit",
        "free_agents" | "expired_contract" | "expired" => "expired_contract",
        "expiring_contract" | "expiring" => "expiring_contract",
        "homegrown" => "homegrown",
        "eu" => "eu",
        "non_eu" => "non_eu",
        "unhappy" => "unhappy",
        "two_footed" => "two_footed",
        "goalkeepers" | "gk" => "goalkeepers",
        "defenders" | "def" => "defenders",
        "midfielders" | "mid" => "midfielders",
        "forwards" | "att" | "strikers" => "forwards",
        "all" | "full" => "all",
        _ => return None,
    };
    Some(canonical)
}

/// The 0-based entry of `canonical` in a Quick Filters menu of `count` entries, or `None` when
/// this menu does not offer it.
///
/// The entries carry no name and their texts are built from game data, not the string table
/// ("Ambidextro", "Contracto Expirado"), so they are told apart by position (ADR 0012, item 2;
/// ADR 0013). The league decides which nation-specific entries exist: a Portuguese-league save
/// shows all 15, an English one 13 (no EU / non-EU). The first two entries and the last seven are
/// counted from their own end; the middle ones resolve only on a recorded layout. The last
/// slot is not a stable All Players control: return no index for `all` in any language.
fn quick_filter_index(canonical: &str, count: usize) -> Option<usize> {
    if canonical == "all" {
        return None;
    }
    let full = QUICK_FILTERS.iter().position(|name| *name == canonical)?;
    let tail_start = QUICK_FILTERS.len() - QUICK_FILTER_TAIL;
    if count < QUICK_FILTER_HEAD + QUICK_FILTER_TAIL {
        return None;
    }
    if full < QUICK_FILTER_HEAD {
        return Some(full);
    }
    if full >= tail_start {
        return Some(count - (QUICK_FILTERS.len() - full));
    }
    match count {
        n if n == QUICK_FILTERS.len() => Some(full),
        QUICK_FILTERS_WITHOUT_EU => (!matches!(canonical, "eu" | "non_eu")).then_some(full),
        _ => None,
    }
}

fn is_unknown_cell(s: &str) -> bool {
    let l = s.to_lowercase();
    matches!(l.as_str(), "desconhecido" | "unknown" | "n/d" | "n/a" | "-")
}

fn parse_player_search_rows(texts: &[Element], limit: usize) -> Vec<Value> {
    let player_indices: Vec<usize> = texts
        .iter()
        .enumerate()
        .filter(|(_, el)| {
            el.name.as_deref() == Some("primary-text") && el.under("player-name-button-template")
        })
        .map(|(i, _)| i)
        .collect();

    let mut out = Vec::new();
    for (pos, &start) in player_indices.iter().enumerate() {
        if out.len() >= limit {
            break;
        }
        let Some(name) = plain(&texts[start]) else {
            continue;
        };
        let status = start
            .checked_sub(1)
            .and_then(|prev| texts.get(prev))
            .filter(|el| el.under("pc-button"))
            .and_then(plain);
        let end = player_indices.get(pos + 1).copied().unwrap_or(texts.len());
        let slice = &texts[start + 1..end];

        // Find the player's age cell (pure integer 14..=55) to anchor columns cleanly even when
        // club or position cells are omitted/unknown.
        let age_idx = slice.iter().position(|el| {
            !el.under("pc-button")
                && plain(el)
                    .and_then(|s| s.parse::<u32>().ok())
                    .is_some_and(|n| (14..=55).contains(&n))
        });
        let age = age_idx.and_then(|i| plain(&slice[i]).and_then(|s| s.parse::<u32>().ok()));

        let before_age = match age_idx {
            Some(i) => &slice[..i],
            None => &[],
        };
        let club = before_age
            .iter()
            .find(|el| el.under("CellButton") && el.name.as_deref() == Some("primary-text"))
            .and_then(plain)
            .filter(|s| !is_unknown_cell(s));
        let position = before_age
            .iter()
            .rev()
            .find(|el| {
                !el.under("pc-button")
                    && !(el.under("CellButton") && el.name.as_deref() == Some("primary-text"))
            })
            .and_then(plain)
            .filter(|s| !is_unknown_cell(s));

        let after_age = match age_idx {
            Some(i) => &slice[i + 1..],
            None => slice,
        };
        let mut estimated_value: Option<String> = None;
        let mut wage: Option<String> = None;
        let mut recommendation: Option<u32> = None;
        for el in after_age {
            if el.under("pc-button") {
                continue;
            }
            let Some(val) = plain(el) else { continue };
            if is_unknown_cell(&val) {
                continue;
            }
            let lower = val.to_lowercase();
            if lower.contains("p/s") || lower.contains("p/w") || lower.contains("p/m") {
                if wage.is_none() {
                    wage = Some(val);
                }
            } else if val.contains('€') || val.contains('£') || val.contains('$') {
                if estimated_value.is_none() {
                    estimated_value = Some(val);
                }
            } else if let Ok(n) = val.parse::<u32>()
                && (1..=20).contains(&n)
            {
                recommendation = Some(n);
            }
        }

        out.push(json!({
            "name": name,
            "status": status,
            "club": club,
            "position": position,
            "age": age,
            "estimated_value": estimated_value,
            "wage": wage,
            "recommendation": recommendation,
        }));
    }
    out
}

/// Parse the lower bound of an FM wage cell (e.g. `"1,4m € - 1,7m € p/s"`, `"600 € - 700 € p/s"`,
/// `"£2.5K p/w"`, `"120m € p/m"`) into approximate weekly currency units.
pub(crate) fn parse_wage_lower_bound(wage: &str) -> Option<u64> {
    let lower = wage.to_lowercase();
    let is_monthly = lower.contains("p/m");
    let first = wage.split('-').next().unwrap_or(wage);
    let cleaned: String = first
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | 'm' | 'M' | 'k' | 'K'))
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    let last = cleaned.chars().last().unwrap_or_default();
    let (num_part, mult) = match last {
        'k' | 'K' => (&cleaned[..cleaned.len() - 1], 1_000.0_f64),
        // In Portuguese FM, `m` = mil (1,000) and `M` = milhão (1,000,000); in English `M` = million.
        'm' => (&cleaned[..cleaned.len() - 1], 1_000.0_f64),
        'M' => (&cleaned[..cleaned.len() - 1], 1_000_000.0_f64),
        _ => (cleaned.as_str(), 1.0_f64),
    };
    let normalized = num_part.replace(',', ".");
    let val: f64 = normalized.parse().ok()?;
    let weekly = if is_monthly {
        (val * mult) / 4.333
    } else {
        val * mult
    };
    Some(weekly.round() as u64)
}

/// Whether a player's `position` string (role or positional label) matches a filter query such as
/// `"GK"`, `"DC"`, `"DL"`, `"DR"`, `"DM"`, `"MC"`, `"AM"`, `"ST"`, or a localized substring.
pub(crate) fn position_matches_filter(position: Option<&str>, filter: &str) -> bool {
    let Some(pos) = position else {
        return false;
    };
    let p = pos.to_lowercase();
    let q = filter.trim().to_lowercase();
    if p.contains(&q) {
        return true;
    }
    let tokens: &[&str] = match q.as_str() {
        "gk" | "gr" | "goalkeeper" => &["guarda-redes", "goalkeeper", "gk", "gr"],
        "cb" | "dc" | "defender" => &[
            "central",
            "stopper",
            "centre-back",
            "d (c)",
            "d (dc)",
            "d (ec)",
        ],
        "fb" | "wb" | "dl" | "dr" | "lb" | "rb" => &[
            "lateral",
            "ala",
            "full-back",
            "wing-back",
            "d (d",
            "d (e",
            "da (",
        ],
        "dm" | "md" | "cdm" => &[
            "pivô",
            "médio defensivo",
            "construtor de jogo recuado",
            "defensive midfielder",
            "anchor",
            "half-back",
            "md",
        ],
        "cm" | "mc" => &[
            "médio",
            "construtor de jogo",
            "mezzala",
            "box-to-box",
            "midfielder",
            "m (c)",
        ],
        "am" | "cam" | "w" | "lw" | "rw" | "winger" => &[
            "médio ofensivo",
            "extremo",
            "avançado aberto",
            "criador livre",
            "winger",
            "inside forward",
            "attacking midfielder",
            "mo (",
        ],
        "st" | "cf" | "fw" | "plc" | "striker" => &[
            "avançado",
            "ponta",
            "striker",
            "poacher",
            "target forward",
            "pl (c)",
        ],
        _ => &[],
    };
    tokens.iter().any(|tok| p.contains(tok))
}

#[derive(Default)]
struct PlayerSearchFilter<'a> {
    position: Option<&'a str>,
    min_age: Option<u64>,
    max_age: Option<u64>,
    max_wage: Option<u64>,
    min_recommendation: Option<u64>,
    name: Option<&'a str>,
}

impl PlayerSearchFilter<'_> {
    fn is_active(&self) -> bool {
        self.position.is_some()
            || self.min_age.is_some()
            || self.max_age.is_some()
            || self.max_wage.is_some()
            || self.min_recommendation.is_some()
            || self.name.is_some()
    }

    fn matches(&self, row: &Value) -> bool {
        if let Some(q) = self.name {
            let n = row["name"].as_str().unwrap_or_default().to_lowercase();
            if !n.contains(&q.to_lowercase()) {
                return false;
            }
        }
        if let Some(pos_q) = self.position
            && !position_matches_filter(row["position"].as_str(), pos_q)
        {
            return false;
        }
        if let Some(min_a) = self.min_age {
            match row["age"].as_u64() {
                Some(a) if a >= min_a => {}
                _ => return false,
            }
        }
        if let Some(max_a) = self.max_age {
            match row["age"].as_u64() {
                Some(a) if a <= max_a => {}
                _ => return false,
            }
        }
        if let Some(min_r) = self.min_recommendation {
            match row["recommendation"].as_u64() {
                Some(r) if r >= min_r => {}
                _ => return false,
            }
        }
        if let Some(max_w) = self.max_wage {
            match row["wage"].as_str().and_then(parse_wage_lower_bound) {
                Some(w) if w <= max_w => {}
                _ => return false,
            }
        }
        true
    }
}

/// The game keeps this control visible but disabled when no search filter is active (#177).
fn player_search_clear_button(root: &str) -> Result<Option<Element>, ToolError> {
    Ok(
        shown(json!({ "name": "label", "under": root, "limit": 40 }))?
            .into_iter()
            .find(|el| el.under("clear-filter-enabled")),
    )
}

/// `all` means the unrestricted *visible* player database. A final Quick Filters row
/// labelled “Completa” (PT) or “Extensive Knowledge” (EN) is not an All Players identity
/// (#238). Verify the game's clear-filter state instead of guessing a localized menu slot.
/// Returns true only if it actually cleared filters; rows read before that are stale.
fn ensure_unfiltered_player_search(root: &str, clear: bool) -> Result<bool, ToolError> {
    let control = wait_for(PLAYER_SEARCH_REPORT, "Clear Filters control", || {
        player_search_clear_button(root)
    })?;
    if control.enabled {
        if !clear {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "quick_filter 'all' needs an unfiltered report, but filters are active and clear is false",
                "Pass clear: true (the default) to search all visible players, or omit quick_filter to keep the current filters.",
            ));
        }
        press(&control)?;
        wait_for(
            PLAYER_SEARCH_REPORT,
            "Clear Filters becoming disabled",
            || Ok(player_search_clear_button(root)?.filter(|button| !button.enabled)),
        )?;
        // The table rebinds after the filters change, just as on the ordinary clear path.
        pause();
        pause();
    }
    Ok(control.enabled)
}

struct SearchPage {
    scope: String,
    scroll: Option<Element>,
    maximum: f64,
    texts: Vec<Element>,
    empty: bool,
}

fn has_bound_player(texts: &[Element]) -> bool {
    texts.iter().any(|el| {
        el.name.as_deref() == Some("primary-text")
            && el.under("player-name-button-template")
            && plain(el).is_some()
    })
}

/// Re-discover the body: the report's filter controls and even the headers can bind
/// before the virtualised player rows. Never cache an initially missing table (#242).
fn first_search_page(
    root: &str,
    strict: bool,
    at_top: &mut Option<(String, f64)>,
) -> Result<SearchPage, ToolError> {
    let table = shown(json!({"name": "playertable", "under": root, "limit": 16}))?
        .into_iter()
        .next();
    let container = table.as_ref().map_or(root, |t| t.path.as_str());
    let mut scroll = None;
    for kind in ["SIScrollView", "ScrollView"] {
        scroll = shown(json!({"type": kind, "under": container, "limit": 40}))?
            .into_iter()
            .find(|el| {
                (table.is_some() || el.under("playertable"))
                    && !el.under("ScrollView_Headers")
                    && !el.under("footer-scrollview")
                    && el.name.as_deref().is_none_or(|name| {
                        name != "ScrollView_Headers" && name != "footer-scrollview"
                    })
            });
        if scroll.is_some() {
            break;
        }
    }
    let scope = scroll
        .as_ref()
        .map_or(container, |el| el.path.as_str())
        .to_owned();
    // The bridge caps even a requested limit of 800 at 200. Scope the text read to
    // the table, not a whole report full of filter labels.
    let read = || -> Result<Vec<Element>, ToolError> {
        let mut texts = shown(json!({"type": "SIText", "under": scope, "limit": 200}))?;
        if strict && table.is_none() && scroll.is_none() {
            texts.retain(|el| el.under("playertable"));
        }
        Ok(texts)
    };
    let mut texts = read()?;
    let mut maximum = 0.0;
    if let Some(body) = &scroll
        && (!strict || has_bound_player(&texts))
    {
        if at_top.as_ref().is_none_or(|(path, _)| path != &body.path) {
            // An unbound body can still advertise zero scroll range. Reset the live
            // body once, after it actually has names, and sample the top viewport.
            let max = bridge::ui_set_value(&body.path, json!(0))
                .ok()
                .and_then(|v| v["max"].as_f64())
                .unwrap_or_default();
            *at_top = Some((body.path.clone(), max));
            pause();
            texts = read()?;
        }
        maximum = at_top.as_ref().map_or(0.0, |(_, max)| *max);
    }
    let mut empty = false;
    if strict
        && !has_bound_player(&texts)
        && let Some(t) = &table
    {
        // A visible, nonempty game's no-items message inside this table is evidence;
        // zero SIText matches, an unrelated inbox, headers or a hidden placeholder are not.
        for marker in shown(json!({"name":"no-items-content","under":t.path,"limit":8}))? {
            if plain(&marker).is_some()
                || shown(json!({"type":"SIText","under":marker.path,"limit":8}))?
                    .iter()
                    .any(|el| plain(el).is_some())
            {
                empty = true;
                break;
            }
        }
    }
    Ok(SearchPage {
        scope,
        scroll,
        maximum,
        texts,
        empty,
    })
}

/// Reapply the current (already verified clear) search once, using the same real
/// Edit Search / Apply controls as recruitment::apply_name_search. No condition is
/// added and no positional knowledge preset is selected.
fn reapply_player_search(root: &str, clear: bool) -> Result<bool, ToolError> {
    const CARD: &str = "PlayerSearchConditionFiltersCard";
    if panel_open(CARD)? {
        return Err(not_confirmed(
            PLAYER_SEARCH_REPORT,
            "an existing search editor is open; finish it before refreshing the player report",
        ));
    }
    // Clearing may rebind the report (and the edit button). Resolve it afterwards.
    ensure_unfiltered_player_search(root, clear)?;
    let Some(edit) = shown(json!({"type":"SIText","name":"label","under":root,"limit":100}))?
        .into_iter()
        .find(|el| {
            el.enabled && el.under("PersonSearchFiltersBlock") && el.under("button-primary-label")
        })
    else {
        return Ok(false);
    };
    press(&edit)?;
    let apply = wait_for(
        CARD,
        "the current search card's primary Apply button",
        || {
            let Some(card) = shown(json!({"name":CARD,"limit":8}))?.into_iter().next() else {
                return Ok(None);
            };
            Ok(
                shown(json!({"type":"SIText","name":"label","under":card.path,"limit":100}))?
                    .into_iter()
                    .find(|el| {
                        el.enabled
                            && el.under("confirm-cancel-buttons")
                            && el.under("button-primary-leading-icon-label")
                    }),
            )
        },
    )?;
    press(&apply)?;
    crate::game::ui::wait_for_panel_closed(CARD, CARD)?;
    Ok(true)
}

fn unfiltered_first_page(clear: bool) -> Result<SearchPage, ToolError> {
    let mut at_top = None;
    let mut last_empty: Option<String> = None;
    let mut tried_refresh = false;
    let mut empty_after = MENU_TRIES;
    for attempt in 0..(MENU_TRIES + READ_BACK_TRIES * 2) {
        if attempt != 0 {
            pause();
        }
        let Some(report) = shown(json!({"name":PLAYER_SEARCH_REPORT,"limit":4}))?
            .into_iter()
            .next()
        else {
            last_empty = None;
            continue;
        };
        let page = match first_search_page(&report.path, true, &mut at_top) {
            Err(e) if crate::game::ui::is_stale_path(&e) => {
                last_empty = None;
                continue;
            }
            result => result?,
        };
        let confirmed_empty = tried_refresh
            && attempt >= empty_after
            && page.empty
            && last_empty.as_ref() == Some(&page.scope);
        if has_bound_player(&page.texts) || confirmed_empty {
            // Search/Apply can make a filter active again after the initial clear.
            // Honour the same caller policy and discard anything sampled before a reset.
            if ensure_unfiltered_player_search(&report.path, clear)? {
                at_top = None;
                last_empty = None;
                empty_after = attempt + MENU_TRIES;
                continue;
            }
            return Ok(page);
        }
        last_empty = page.empty.then(|| page.scope.clone());
        if attempt >= MENU_TRIES && !tried_refresh {
            tried_refresh = true;
            if reapply_player_search(&report.path, clear)? {
                // An unchanged Apply can leave the old empty message visible for a few frames.
                empty_after = attempt + MENU_TRIES;
                at_top = None;
                last_empty = None;
            }
        }
    }
    Err(not_confirmed(
        PLAYER_SEARCH_REPORT,
        "the unfiltered player table showed neither bound player names nor a confirmed empty state; inspect PlayerSearchReport and retry",
    ))
}

/// Open `PlayerSearchReport` and return its shown root path.
pub(crate) fn open_player_search_report() -> Result<String, ToolError> {
    if !crate::game::secondary_tabs::open_by_event(RECRUITMENT_SCREEN, PLAYER_SEARCH_REPORT)? {
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(PLAYER_SEARCH_REPORT, RECRUITMENT_SCREEN)?;
        pause();
    }
    let root = wait_for(PLAYER_SEARCH_REPORT, "PlayerSearchReport showing", || {
        Ok(find(json!({ "name": PLAYER_SEARCH_REPORT, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown)
            .map(|el| el.path))
    })?;
    pause();
    Ok(root)
}

/// The `game_player_search` tool: open `PlayerSearchReport` (`RecruitmentScreen -> Base de dados
/// de Jogadores`) via `SelectSubtabEvent`, optionally clear active filters and apply a built-in
/// quick filter (`free_agents`/`expired_contract`, `loan_listed`, `transfer_listed`,
/// `expiring_contract`, `unhappy`, `goalkeepers`, `defenders`, `midfielders`, `forwards`, etc.),
/// scroll the virtualised `playertable`, and optionally combine position/age/wage/recommendation
/// filters over the fog-of-war-safe rows.
pub fn player_search(arguments: &Value) -> ToolResult {
    let quick_filter = arguments
        .get("quick_filter")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let canonical = match quick_filter {
        Some(q) => match quick_filter_canonical(q) {
            Some(canonical) => Some(canonical),
            None => {
                return Err(ToolError::invalid(
                    format!("unknown quick_filter {q:?}"),
                    "Pass one of: transfer_listed, loan_listed, free_agents (expired_contract), expiring_contract, no_work_permit, homegrown, eu, non_eu, unhappy, two_footed, goalkeepers, defenders, midfielders, forwards, all.",
                ));
            }
        },
        None => None,
    };
    let clear = arguments
        .get("clear")
        .and_then(Value::as_bool)
        .unwrap_or(canonical.is_some());
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, 100))
        .unwrap_or(25);
    let filter = PlayerSearchFilter {
        position: arguments
            .get("position")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        min_age: arguments.get("min_age").and_then(Value::as_u64),
        max_age: arguments.get("max_age").and_then(Value::as_u64),
        max_wage: arguments.get("max_wage").and_then(Value::as_u64),
        min_recommendation: arguments.get("min_recommendation").and_then(Value::as_u64),
        name: arguments
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    };

    let root = open_player_search_report()?;

    // With nothing filtered the game keeps the Clear Filters button but disables it (#177).
    if canonical == Some("all") {
        ensure_unfiltered_player_search(&root, clear)?;
    } else if clear
        && let Some(clear_btn) = player_search_clear_button(&root)?
        && clear_btn.enabled
    {
        press(&clear_btn)?;
        pause();
        pause();
    }

    let mut applied_label: Option<String> = None;
    if let Some(canonical) = canonical.filter(|name| *name != "all") {
        let dropdown = shown(json!({ "type": "SIText", "under": root, "limit": 120 }))?
            .into_iter()
            .find(|el| el.under("quick-filters-dropdown"))
            .ok_or_else(|| {
                not_confirmed(
                    PLAYER_SEARCH_REPORT,
                    "quick-filters-dropdown not found on PlayerSearchReport",
                )
            })?;
        press(&dropdown)?;
        // `FloatingElement` can be shown a frame before the Quick Filters rows bind, so wait for
        // a menu that holds children and labels, not just one that is shown.
        let items = wait_for(PLAYER_SEARCH_REPORT, "Quick Filters menu opening", || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 5 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            let items = shown(json!({ "type": "SIText", "under": menu.path, "limit": 40 }))?;
            Ok((!items.is_empty()).then_some(items))
        })?;
        if items.len() < QUICK_FILTER_HEAD + QUICK_FILTER_TAIL {
            // Not a Quick Filters menu (every league's has at least the shared head and tail):
            // another popup, or one still binding. Close it and report, rather than blaming the
            // filter the caller asked for.
            let offered: Vec<String> = items.iter().filter_map(plain).collect();
            let _ = press(&dropdown);
            return Err(not_confirmed(
                PLAYER_SEARCH_REPORT,
                format!(
                    "the menu opened by quick-filters-dropdown holds {} entries ({}), fewer than any Quick Filters menu ({})",
                    offered.len(),
                    offered.join(", "),
                    QUICK_FILTER_HEAD + QUICK_FILTER_TAIL
                ),
            ));
        }
        let Some(choice) =
            quick_filter_index(canonical, items.len()).and_then(|idx| items.get(idx))
        else {
            let offered: Vec<String> = items.iter().filter_map(plain).collect();
            // Close the menu again; the dropdown toggles it.
            let _ = press(&dropdown);
            return Err(ToolError::invalid(
                format!(
                    "quick_filter {canonical:?} is not offered by this league's Quick Filters menu ({} entries: {})",
                    offered.len(),
                    offered.join(", ")
                ),
                "Pass another quick_filter, or search without one and filter with position, min_age, max_age, max_wage or name.",
            )
            .with_details(json!({ "offered": offered })));
        };
        applied_label = plain(choice);
        press(choice)?;
        pause();
        pause();
        pause();
    }

    let first = if canonical == Some("all") {
        unfiltered_first_page(clear)?
    } else {
        first_search_page(&root, false, &mut None)?
    };

    let mut players: Vec<Value> = Vec::new();
    let mut seen: std::collections::HashSet<(String, Option<u64>, Option<String>)> =
        std::collections::HashSet::new();
    // Returns `(new_unique_rows_seen, matched_rows_added)` so scrolling stops only when the
    // viewport stops yielding *any* new rows, not just when one page happens to have 0 matches.
    let collect_page =
        |texts: &[Element],
         out: &mut Vec<Value>,
         seen: &mut std::collections::HashSet<(String, Option<u64>, Option<String>)>|
         -> (usize, usize) {
            let mut newly_seen = 0usize;
            let mut matched = 0usize;
            for row in parse_player_search_rows(texts, usize::MAX) {
                if out.len() >= limit {
                    break;
                }
                let key = (
                    row["name"].as_str().unwrap_or_default().to_lowercase(),
                    row["age"].as_u64(),
                    row["club"].as_str().map(str::to_lowercase),
                );
                if seen.insert(key) {
                    newly_seen += 1;
                    if filter.matches(&row) {
                        out.push(row);
                        matched += 1;
                    }
                }
            }
            (newly_seen, matched)
        };

    let max_scroll_pages = if filter.is_active() { 40 } else { 20 };
    collect_page(&first.texts, &mut players, &mut seen);
    if let Some(scroll) = &first.scroll {
        let max = first.maximum;
        let text_scope = &first.scope;
        let mut offset = 0.0_f64;
        let mut stale_pages = 0usize;
        for _ in 0..max_scroll_pages {
            if players.len() >= limit || stale_pages >= 2 || offset >= max {
                break;
            }
            offset = (offset + 520.0).min(max);
            if bridge::ui_set_value(&scroll.path, json!(offset)).is_err() {
                break;
            }
            pause();
            let page_texts = shown(json!({ "type": "SIText", "under": text_scope, "limit": 800 }))?;
            let (newly_seen, _) = collect_page(&page_texts, &mut players, &mut seen);
            if newly_seen == 0 {
                stale_pages += 1;
            } else {
                stale_pages = 0;
            }
        }
        let _ = bridge::ui_set_value(&scroll.path, json!(0.0));
    }

    let mut reply = json!({
        "fog_of_war_safe": true,
        "quick_filter": canonical,
        "quick_filter_label": applied_label,
        "scanned": seen.len(),
        "count": players.len(),
        "players": players,
    });
    if canonical == Some("all") {
        reply["quick_filter_resolution"] = json!("unfiltered_report");
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_focus_name_shared_by_two_focuses_is_ambiguous() {
        let names = ["Portugal", "Europa", "portugal"];
        assert!(is_ambiguous(&names, "Portugal"));
        assert!(is_ambiguous(&names, "PORTUGAL"));
        assert!(!is_ambiguous(&names, "Europa"));
        assert!(!is_ambiguous(&names, "Espanha"));
    }

    #[test]
    fn row_paths_are_the_common_prefix_and_one_segment() {
        let paths = [
            "0/6/0/2/0/0/0/3/0/0/0",
            "0/6/0/2/0/0/1/3/0/0/0",
            "0/6/0/2/0/0/15/3/0/0/0",
        ];
        assert_eq!(
            row_paths(&paths),
            vec!["0/6/0/2/0/0/0", "0/6/0/2/0/0/1", "0/6/0/2/0/0/15"]
        );
        assert!(row_paths(&["0/6/0/2/0/0/0/3"]).is_empty());
        assert!(row_paths(&[]).is_empty());
    }

    #[test]
    fn parses_recruitment_focuses() {
        let rows = vec![
            (Some("HeaderTitle".into()), "Focos (2)".into()),
            (Some("text".into()), "América do Norte".into()),
            (None, "34 resultados".into()),
            (Some("text".into()), "A Decorrer".into()),
            (Some("text".into()), "34".into()),
        ];
        let parsed = parse_focuses(&rows);
        assert_eq!(parsed["count"], json!(1));
        assert_eq!(parsed["focuses"][0]["name"], json!("América do Norte"));
        assert_eq!(parsed["focuses"][0]["count"], json!(34));
    }

    #[test]
    fn rejects_unknown_section_before_bridge() {
        let err = scouting_read(&json!({"section": "bogus"})).unwrap_err();
        assert_eq!(err.code, crate::reply::Code::InvalidArgument);
    }

    #[test]
    fn pick_shortlist_duration_maps_canonical_slots_in_any_language() {
        let fr: Vec<String> = ["Indéfiniment", "1 mois", "3 mois", "6 mois", "1 an"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(pick_shortlist_duration(&fr, "indefinitely"), Some(0));
        assert_eq!(pick_shortlist_duration(&fr, "1 month"), Some(1));
        assert_eq!(pick_shortlist_duration(&fr, "3m"), Some(2));
        assert_eq!(pick_shortlist_duration(&fr, "6 meses"), Some(3));
        assert_eq!(pick_shortlist_duration(&fr, "1 year"), Some(4));
        assert_eq!(pick_shortlist_duration(&fr, "3 mois"), Some(2));
        assert_eq!(pick_shortlist_duration(&fr, "unknown"), None);
    }

    #[test]
    fn extract_remove_shortlist_handles_plain_and_nested_parentheses() {
        assert_eq!(
            extract_remove_shortlist("Remove From Shortlist (AlphaList)"),
            Some("AlphaList")
        );
        assert_eq!(
            extract_remove_shortlist("Remove From Shortlist ((Default))"),
            Some("(Default)")
        );
        assert_eq!(
            extract_remove_shortlist("Retirar da Lista Preferencial ((Predefinida))"),
            Some("(Predefinida)")
        );
        assert_eq!(
            extract_remove_shortlist("Remove From Shortlist (Squad (U21))"),
            Some("Squad (U21)")
        );
        assert_eq!(extract_remove_shortlist("Remove From Shortlist"), None);
        assert_eq!(extract_remove_shortlist("Remove From Shortlist ()"), None);
    }

    #[test]
    fn shortlist_manage_validates_action_and_move_shortlist_before_bridge() {
        let err = shortlist_manage(&json!({ "player": "Synthetic Player", "action": "bogus" }))
            .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);

        let err = shortlist_manage(&json!({ "player": "Synthetic Player", "action": "move" }))
            .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);

        let err = shortlist_manage(&json!({
            "player": "Synthetic Player",
            "action": "add",
            "shortlist": "   ",
        }))
        .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);

        // Engine dry-run also rejects action=move without shortlist before bridge.
        let err = crate::engine::execute(
            "game_shortlist_manage",
            &json!({ "player": "Synthetic Player", "action": "move" }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
    }

    struct ShortlistMenuMock {
        pt: bool,
        player: String,
        /// SUB0 entries:
        /// - add_lists: Some(vec![]) => single-shortlist mode (SUB1 is durations)
        /// - add_lists: Some(vec!["Alpha", "(Default)"]) => multi-shortlist mode (SUB1 -> SUB2)
        /// - add_lists: None => no Add To Shortlist entry
        add_lists: Option<Vec<String>>,
        /// Move destination entries: Some(vec![(name, has_duration_submenu)])
        move_lists: Option<Vec<(String, bool)>>,
        /// Remove entry:
        /// - None => no Remove From Shortlist entry
        /// - Some((label, vec![])) => direct row without ChildDropdown
        /// - Some((label, vec!["Alpha", "(Default)"])) => multi-shortlist remove submenu
        remove_entry: Option<(String, Vec<String>)>,
        remove_triggers_modal: bool,
        menu_open: bool,
        sub1_kind: Option<&'static str>, // "add" | "move" | "remove"
        sub2_open: bool,
        modal_open: bool,
        pressed: Vec<String>,
    }

    impl ShortlistMenuMock {
        fn durations(&self) -> [&'static str; 5] {
            if self.pt {
                ["Indefinidamente", "1 Mês", "3 Meses", "6 Meses", "1 Ano"]
            } else {
                ["Indefinitely", "1 Month", "3 Months", "6 Months", "1 Year"]
            }
        }

        fn elements(&self) -> Vec<Value> {
            use crate::game::ui::fake;
            let transfer_label = if self.pt {
                "Transferência"
            } else {
                "Transfer"
            };
            let add_label = if self.pt {
                "Juntar à Lista Preferencial"
            } else {
                "Add To Shortlist"
            };
            let move_label = if self.pt {
                "Mover Para Lista Preferencial"
            } else {
                "Move To Shortlist"
            };
            let mut nodes = vec![
                fake::element("0/report", Some("PlayerReport"), "Panel", None, &[]),
                fake::element(
                    "0/report/name",
                    Some("PlayerName"),
                    "SIText",
                    Some(&self.player),
                    &["PlayerReport"],
                ),
                fake::element(
                    "0/report/tabs/transfer",
                    Some("TabLabel"),
                    "SIText",
                    Some(transfer_label),
                    &["SecondaryTabsList", "PlayerReport"],
                ),
            ];

            if self.menu_open {
                let children = if self.sub2_open {
                    3
                } else if self.sub1_kind.is_some() {
                    2
                } else {
                    1
                };
                let mut fe =
                    fake::element("0/fe", Some("FloatingElement"), "VisualElement", None, &[]);
                fe["children"] = json!(children);
                nodes.push(fe);

                let mut row_idx = 0usize;
                if self.add_lists.is_some() {
                    let rp = format!("0/fe/0/{row_idx}");
                    nodes.push(fake::element(
                        &rp,
                        None,
                        "DropdownRow",
                        None,
                        &["FloatingElement"],
                    ));
                    nodes.push(fake::element(
                        &format!("{rp}/label"),
                        Some("text"),
                        "SIText",
                        Some(add_label),
                        &["DropdownRow", "FloatingElement"],
                    ));
                    nodes.push(fake::element(
                        &format!("{rp}/child"),
                        Some("ChildDropdown"),
                        "VisualElement",
                        None,
                        &["DropdownRow", "FloatingElement"],
                    ));
                    row_idx += 1;
                }
                if self.move_lists.is_some() {
                    let rp = format!("0/fe/0/{row_idx}");
                    nodes.push(fake::element(
                        &rp,
                        None,
                        "DropdownRow",
                        None,
                        &["FloatingElement"],
                    ));
                    nodes.push(fake::element(
                        &format!("{rp}/label"),
                        Some("text"),
                        "SIText",
                        Some(move_label),
                        &["DropdownRow", "FloatingElement"],
                    ));
                    nodes.push(fake::element(
                        &format!("{rp}/child"),
                        Some("ChildDropdown"),
                        "VisualElement",
                        None,
                        &["DropdownRow", "FloatingElement"],
                    ));
                    row_idx += 1;
                }
                if let Some((ref rem_label, ref rem_lists)) = self.remove_entry {
                    let rp = format!("0/fe/0/{row_idx}");
                    nodes.push(fake::element(
                        &rp,
                        None,
                        "DropdownRow",
                        None,
                        &["FloatingElement"],
                    ));
                    nodes.push(fake::element(
                        &format!("{rp}/label"),
                        Some("text"),
                        "SIText",
                        Some(rem_label),
                        &["DropdownRow", "FloatingElement"],
                    ));
                    if !rem_lists.is_empty() {
                        nodes.push(fake::element(
                            &format!("{rp}/child"),
                            Some("ChildDropdown"),
                            "VisualElement",
                            None,
                            &["DropdownRow", "FloatingElement"],
                        ));
                    }
                }

                match self.sub1_kind {
                    Some("add") => {
                        if let Some(ref lists) = self.add_lists {
                            if lists.is_empty() {
                                for (i, dur) in self.durations().iter().enumerate() {
                                    let rp = format!("0/fe/1/{i}");
                                    nodes.push(fake::element(
                                        &rp,
                                        None,
                                        "DropdownRow",
                                        None,
                                        &["FloatingElement"],
                                    ));
                                    nodes.push(fake::element(
                                        &format!("{rp}/label"),
                                        Some("text"),
                                        "SIText",
                                        Some(dur),
                                        &["DropdownRow", "FloatingElement"],
                                    ));
                                }
                            } else {
                                for (i, name) in lists.iter().enumerate() {
                                    let rp = format!("0/fe/1/{i}");
                                    nodes.push(fake::element(
                                        &rp,
                                        None,
                                        "DropdownRow",
                                        None,
                                        &["FloatingElement"],
                                    ));
                                    nodes.push(fake::element(
                                        &format!("{rp}/label"),
                                        Some("text"),
                                        "SIText",
                                        Some(name),
                                        &["DropdownRow", "FloatingElement"],
                                    ));
                                    nodes.push(fake::element(
                                        &format!("{rp}/child"),
                                        Some("ChildDropdown"),
                                        "VisualElement",
                                        None,
                                        &["DropdownRow", "FloatingElement"],
                                    ));
                                }
                            }
                        }
                    }
                    Some("move") => {
                        if let Some(ref dests) = self.move_lists {
                            for (i, (name, has_sub)) in dests.iter().enumerate() {
                                let rp = format!("0/fe/1/{i}");
                                nodes.push(fake::element(
                                    &rp,
                                    None,
                                    "DropdownRow",
                                    None,
                                    &["FloatingElement"],
                                ));
                                nodes.push(fake::element(
                                    &format!("{rp}/label"),
                                    Some("text"),
                                    "SIText",
                                    Some(name),
                                    &["DropdownRow", "FloatingElement"],
                                ));
                                if *has_sub {
                                    nodes.push(fake::element(
                                        &format!("{rp}/child"),
                                        Some("ChildDropdown"),
                                        "VisualElement",
                                        None,
                                        &["DropdownRow", "FloatingElement"],
                                    ));
                                }
                            }
                        }
                    }
                    Some("remove") => {
                        if let Some((_, ref rem_lists)) = self.remove_entry {
                            for (i, name) in rem_lists.iter().enumerate() {
                                let rp = format!("0/fe/1/{i}");
                                nodes.push(fake::element(
                                    &rp,
                                    None,
                                    "DropdownRow",
                                    None,
                                    &["FloatingElement"],
                                ));
                                nodes.push(fake::element(
                                    &format!("{rp}/label"),
                                    Some("text"),
                                    "SIText",
                                    Some(name),
                                    &["DropdownRow", "FloatingElement"],
                                ));
                            }
                        }
                    }
                    _ => {}
                }

                if self.sub2_open {
                    for (i, dur) in self.durations().iter().enumerate() {
                        let rp = format!("0/fe/2/{i}");
                        nodes.push(fake::element(
                            &rp,
                            None,
                            "DropdownRow",
                            None,
                            &["FloatingElement"],
                        ));
                        nodes.push(fake::element(
                            &format!("{rp}/label"),
                            Some("text"),
                            "SIText",
                            Some(dur),
                            &["DropdownRow", "FloatingElement"],
                        ));
                    }
                }
            }

            if self.modal_open {
                nodes.push(fake::element(
                    "0/modal",
                    Some("GenericModalDialog"),
                    "Panel",
                    None,
                    &[],
                ));
                nodes.push(fake::element(
                    "0/modal/yes",
                    Some("label"),
                    "SIText",
                    Some(if self.pt { "Sim" } else { "Yes" }),
                    &["GenericModalDialog"],
                ));
            }
            nodes
        }
    }

    fn start_shortlist_menu_server(
        state: std::sync::Arc<std::sync::Mutex<ShortlistMenuMock>>,
    ) -> crate::game::bridge::tests::ScriptedServer {
        use crate::game::bridge::tests::{ScriptedServer, id_of};
        use crate::game::ui::fake;
        ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let op = req["op"].as_str().unwrap();
            let reply = match op {
                "game_state" => {
                    let st = state.lock().unwrap();
                    let mut panels = vec!["PlayerReport"];
                    if st.modal_open {
                        panels.push("GenericModalDialog");
                    }
                    json!({ "is_live_match": false, "open_panels": panels })
                }
                "ui_find" => {
                    let nodes = state.lock().unwrap().elements();
                    fake::find(&nodes, &req)
                }
                "ui_press" => {
                    let mut st = state.lock().unwrap();
                    let path = req["path"].as_str().unwrap().to_string();
                    st.pressed.push(path.clone());
                    if path == "0/report/tabs/transfer" {
                        st.menu_open = !st.menu_open;
                        st.sub1_kind = None;
                        st.sub2_open = false;
                    } else if path.starts_with("0/fe/0/") && path.ends_with("/child") {
                        let idx: usize = path
                            .strip_prefix("0/fe/0/")
                            .unwrap()
                            .strip_suffix("/child")
                            .unwrap()
                            .parse()
                            .unwrap();
                        let mut kinds = Vec::new();
                        if st.add_lists.is_some() {
                            kinds.push("add");
                        }
                        if st.move_lists.is_some() {
                            kinds.push("move");
                        }
                        if st
                            .remove_entry
                            .as_ref()
                            .is_some_and(|(_, ls)| !ls.is_empty())
                        {
                            kinds.push("remove");
                        }
                        st.sub1_kind = kinds.get(idx).copied();
                        st.sub2_open = false;
                    } else if path.starts_with("0/fe/0/") && path.ends_with("/label") {
                        st.menu_open = false;
                        if st.remove_triggers_modal {
                            st.modal_open = true;
                        }
                    } else if path.starts_with("0/fe/1/") && path.ends_with("/child") {
                        st.sub2_open = true;
                    } else if path.starts_with("0/fe/1/") && path.ends_with("/label") {
                        let was_remove = st.sub1_kind == Some("remove");
                        st.menu_open = false;
                        st.sub1_kind = None;
                        if was_remove && st.remove_triggers_modal {
                            st.modal_open = true;
                        }
                    } else if path.starts_with("0/fe/2/") {
                        st.menu_open = false;
                        st.sub1_kind = None;
                        st.sub2_open = false;
                    } else if path == "0/modal/yes" {
                        st.modal_open = false;
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": reply }).to_string()
        })
    }

    #[test]
    fn shortlist_manage_single_shortlist_add_and_rejects_explicit_shortlist() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        for (pt, player, dur_in, dur_out) in [
            (false, "Synthetic Forward", "3 months", "3 Months"),
            (true, "Jogador Sintetico", "3 meses", "3 Meses"),
        ] {
            let state = Arc::new(Mutex::new(ShortlistMenuMock {
                pt,
                player: player.to_string(),
                add_lists: Some(vec![]),
                move_lists: None,
                remove_entry: None,
                remove_triggers_modal: false,
                menu_open: false,
                sub1_kind: None,
                sub2_open: false,
                modal_open: false,
                pressed: Vec::new(),
            }));
            let srv = start_shortlist_menu_server(state.clone());
            let _env = BridgeEnv::set(srv.addr());

            // Explicit shortlist fails closed in single-shortlist mode without pressing any duration.
            let err = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "add",
                    "shortlist": "AlphaList",
                    "apply": true,
                }),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument);
            assert!(
                !state
                    .lock()
                    .unwrap()
                    .pressed
                    .iter()
                    .any(|p| p.starts_with("0/fe/1/"))
            );

            // Omitting shortlist picks the duration in SUB1 as before.
            let reply = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "add",
                    "duration": dur_in,
                    "apply": true,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
            assert_eq!(reply["changed"], true);
            assert_eq!(reply["action"], "add");
            assert_eq!(reply["player"], player);
            assert_eq!(reply["duration"], dur_out);
            assert!(reply.get("shortlist").is_none());
        }
    }

    #[test]
    fn shortlist_manage_multi_shortlist_add_in_en_and_pt_and_fail_closed_guards() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        for (pt, player, list_a, list_b, dur_in, dur_out) in [
            (
                false,
                "Synthetic Winger",
                "AlphaList",
                "(Default)",
                "6 months",
                "6 Months",
            ),
            (
                true,
                "Extremo Sintetico",
                "ListaBeta",
                "(Predefinida)",
                "6 meses",
                "6 Meses",
            ),
        ] {
            let state = Arc::new(Mutex::new(ShortlistMenuMock {
                pt,
                player: player.to_string(),
                add_lists: Some(vec![list_a.to_string(), list_b.to_string()]),
                move_lists: None,
                remove_entry: None,
                remove_triggers_modal: false,
                menu_open: false,
                sub1_kind: None,
                sub2_open: false,
                modal_open: false,
                pressed: Vec::new(),
            }));
            let srv = start_shortlist_menu_server(state.clone());
            let _env = BridgeEnv::set(srv.addr());

            // 1. Omitting shortlist with >1 shortlist fails closed listing available shortlists.
            let err = crate::engine::execute(
                "game_shortlist_manage",
                &json!({ "player": player, "action": "add", "apply": true }),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument);
            assert!(err.next_step.contains(list_a));
            assert!(err.next_step.contains(list_b));
            assert!(!state.lock().unwrap().sub2_open);

            // 2. Unknown shortlist fails closed listing available shortlists.
            let err = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "add",
                    "shortlist": "MissingList",
                    "apply": true,
                }),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument);
            assert!(err.next_step.contains(list_a));

            // 3. Matching target shortlist (case-insensitive) opens SUB2 and selects duration.
            let reply = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "add",
                    "shortlist": list_a.to_lowercase(),
                    "duration": dur_in,
                    "apply": true,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
            assert_eq!(reply["changed"], true);
            assert_eq!(reply["action"], "add");
            assert_eq!(reply["player"], player);
            assert_eq!(reply["shortlist"], list_a);
            assert_eq!(reply["duration"], dur_out);

            // 4. Exactly 1 shortlist row in SUB1 (e.g. player already on others) works when shortlist omitted.
            state.lock().unwrap().add_lists = Some(vec![list_b.to_string()]);
            let reply = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "add",
                    "apply": true,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
            assert_eq!(reply["changed"], true);
            assert_eq!(reply["shortlist"], list_b);
            assert_eq!(
                reply["duration"],
                if pt {
                    "Indefinidamente"
                } else {
                    "Indefinitely"
                }
            );

            // 5. Ambiguous duplicate case-insensitive shortlists fail closed.
            state.lock().unwrap().add_lists = Some(vec!["DupList".into(), "duplist".into()]);
            let err = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "add",
                    "shortlist": "DupList",
                    "apply": true,
                }),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument);
        }
    }

    #[test]
    fn shortlist_manage_move_with_duration_submenu_and_direct_row_in_en_and_pt() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        for (pt, player, dest_sub, dest_direct, dur_in, dur_out) in [
            (
                false,
                "Synthetic Defender",
                "(Default)",
                "DirectList",
                "1 year",
                "1 Year",
            ),
            (
                true,
                "Defesa Sintetico",
                "(Predefinida)",
                "ListaDireta",
                "1 ano",
                "1 Ano",
            ),
        ] {
            let state = Arc::new(Mutex::new(ShortlistMenuMock {
                pt,
                player: player.to_string(),
                add_lists: None,
                move_lists: Some(vec![
                    (dest_sub.to_string(), true),
                    (dest_direct.to_string(), false),
                ]),
                remove_entry: Some((
                    if pt {
                        "Retirar da Lista Preferencial (AlphaList)".to_string()
                    } else {
                        "Remove From Shortlist (AlphaList)".to_string()
                    },
                    vec![],
                )),
                remove_triggers_modal: false,
                menu_open: false,
                sub1_kind: None,
                sub2_open: false,
                modal_open: false,
                pressed: Vec::new(),
            }));
            let srv = start_shortlist_menu_server(state.clone());
            let _env = BridgeEnv::set(srv.addr());

            // 1. Move with duration submenu (SUB1 -> SUB2).
            let reply = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "move",
                    "shortlist": dest_sub.to_lowercase(),
                    "duration": dur_in,
                    "apply": true,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
            assert_eq!(reply["changed"], true);
            assert_eq!(reply["action"], "move");
            assert_eq!(reply["player"], player);
            assert_eq!(reply["shortlist"], dest_sub);
            assert_eq!(reply["duration"], dur_out);

            // 2. Move when destination row has no ChildDropdown clicks row directly.
            let reply = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "move",
                    "shortlist": dest_direct,
                    "apply": true,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
            assert_eq!(reply["changed"], true);
            assert_eq!(reply["action"], "move");
            assert_eq!(reply["shortlist"], dest_direct);
            assert_eq!(reply["duration"], Value::Null);

            // 3. Unknown destination shortlist fails closed listing destinations.
            let err = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "move",
                    "shortlist": "UnknownDest",
                    "apply": true,
                }),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument);
            assert!(err.next_step.contains(dest_sub));

            // 4. No Move To Shortlist row (player not shortlisted) returns NotConfirmed.
            {
                let mut st = state.lock().unwrap();
                st.move_lists = None;
                st.remove_entry = None;
                st.add_lists = Some(vec![dest_sub.to_string()]);
            }
            let err = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "move",
                    "shortlist": dest_sub,
                    "apply": true,
                }),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::NotConfirmed);
        }
    }

    #[test]
    fn shortlist_manage_remove_single_row_and_multi_shortlist_submenu_with_guards() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        // 1. Direct remove row naming a single shortlist: refuses wrong shortlist, allows matching.
        for (pt, player, label, actual_list) in [
            (
                false,
                "Synthetic Keeper",
                "Remove From Shortlist (AlphaList)",
                "AlphaList",
            ),
            (
                true,
                "Guardiao Sintetico",
                "Retirar da Lista Preferencial ((Predefinida))",
                "(Predefinida)",
            ),
        ] {
            let state = Arc::new(Mutex::new(ShortlistMenuMock {
                pt,
                player: player.to_string(),
                add_lists: None,
                move_lists: None,
                remove_entry: Some((label.to_string(), vec![])),
                remove_triggers_modal: true,
                menu_open: false,
                sub1_kind: None,
                sub2_open: false,
                modal_open: false,
                pressed: Vec::new(),
            }));
            let srv = start_shortlist_menu_server(state.clone());
            let _env = BridgeEnv::set(srv.addr());

            let err = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "remove",
                    "shortlist": "DifferentList",
                    "apply": true,
                }),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument);
            assert!(
                !state
                    .lock()
                    .unwrap()
                    .pressed
                    .iter()
                    .any(|p| p.starts_with("0/fe/0/"))
            );

            let reply = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": player,
                    "action": "remove",
                    "shortlist": actual_list.to_lowercase(),
                    "apply": true,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
            assert_eq!(reply["changed"], true);
            assert_eq!(reply["action"], "remove");
            assert_eq!(reply["shortlist"], actual_list);
            assert_eq!(reply["entry"], label);
            assert_eq!(reply["dialog_confirmed"], true);
        }

        // 2. Multi-shortlist remove row (ChildDropdown=True): fails closed if omitted with >1,
        //    succeeds with explicit target or when 1 row listed, and confirms GenericModalDialog.
        let state = Arc::new(Mutex::new(ShortlistMenuMock {
            pt: false,
            player: "Synthetic Midfielder".to_string(),
            add_lists: None,
            move_lists: None,
            remove_entry: Some((
                "Remove From Shortlist".to_string(),
                vec!["AlphaList".to_string(), "(Default)".to_string()],
            )),
            remove_triggers_modal: true,
            menu_open: false,
            sub1_kind: None,
            sub2_open: false,
            modal_open: false,
            pressed: Vec::new(),
        }));
        let srv = start_shortlist_menu_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());

        let err = crate::engine::execute(
            "game_shortlist_manage",
            &json!({ "player": "Synthetic Midfielder", "action": "remove", "apply": true }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        assert!(err.next_step.contains("AlphaList"));
        assert!(err.next_step.contains("(Default)"));

        let reply = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Synthetic Midfielder",
                "action": "remove",
                "shortlist": "(default)",
                "apply": true,
            }),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
        assert_eq!(reply["changed"], true);
        assert_eq!(reply["action"], "remove");
        assert_eq!(reply["shortlist"], "(Default)");
        assert_eq!(reply["dialog_confirmed"], true);

        // Single row in SUB1 remove submenu succeeds even with shortlist omitted.
        state.lock().unwrap().remove_entry = Some((
            "Remove From Shortlist".to_string(),
            vec!["AlphaList".to_string()],
        ));
        let reply = crate::engine::execute(
            "game_shortlist_manage",
            &json!({ "player": "Synthetic Midfielder", "action": "remove", "apply": true }),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
        assert_eq!(reply["changed"], true);
        assert_eq!(reply["shortlist"], "AlphaList");
        assert_eq!(reply["dialog_confirmed"], true);
    }

    #[test]
    fn shortlist_manage_rejects_whitespace_shortlist_in_dry_run_on_all_actions() {
        for action in ["add", "remove", "move"] {
            let err = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "player": "Synthetic Player",
                    "action": action,
                    "shortlist": "   ",
                }),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument, "action={action}");
        }
    }

    #[test]
    fn shortlist_manage_unnamed_remove_and_add_fail_closed_and_dismiss_menu() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        // 1. Unnamed single remove row ("Remove From Shortlist") rejects explicit shortlist on both remove and add.
        let state = Arc::new(Mutex::new(ShortlistMenuMock {
            pt: false,
            player: "Synthetic Player".to_string(),
            add_lists: None,
            move_lists: None,
            remove_entry: Some(("Remove From Shortlist".to_string(), vec![])),
            remove_triggers_modal: true,
            menu_open: false,
            sub1_kind: None,
            sub2_open: false,
            modal_open: false,
            pressed: Vec::new(),
        }));
        let srv = start_shortlist_menu_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());

        let err = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Synthetic Player",
                "action": "remove",
                "shortlist": "AlphaList",
                "apply": true,
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        assert!(
            !state.lock().unwrap().menu_open,
            "menu must be dismissed on error"
        );
        assert!(
            !state
                .lock()
                .unwrap()
                .pressed
                .iter()
                .any(|p| p.starts_with("0/fe/0/")),
            "must not press unnamed remove row when shortlist was explicitly requested"
        );

        let err = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Synthetic Player",
                "action": "add",
                "shortlist": "AlphaList",
                "apply": true,
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        assert!(
            !state.lock().unwrap().menu_open,
            "menu must be dismissed on error"
        );

        // Next call without shortlist succeeds cleanly because the menu was dismissed!
        let reply = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Synthetic Player",
                "action": "add",
                "apply": true,
            }),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
        assert_eq!(reply["changed"], false);
        assert_eq!(reply["already_shortlisted"], true);
        assert!(
            !state.lock().unwrap().menu_open,
            "menu must be dismissed on no-op"
        );
    }

    #[test]
    fn shortlist_manage_add_returns_already_shortlisted_when_on_target_and_other_lists_exist_and_unicode_folds()
     {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        // 1. Player is already on "Época" (single remove row) while "ListaB" is available in Add.
        let state = Arc::new(Mutex::new(ShortlistMenuMock {
            pt: true,
            player: "Jogador Sintetico".to_string(),
            add_lists: Some(vec!["ListaB".to_string()]),
            move_lists: Some(vec![("ListaB".to_string(), true)]),
            remove_entry: Some(("Retirar da Lista Preferencial (Época)".to_string(), vec![])),
            remove_triggers_modal: false,
            menu_open: false,
            sub1_kind: None,
            sub2_open: false,
            modal_open: false,
            pressed: Vec::new(),
        }));
        let srv = start_shortlist_menu_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());

        let reply = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Jogador Sintetico",
                "action": "add",
                "shortlist": "época",
                "apply": true,
            }),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
        assert_eq!(reply["changed"], false);
        assert_eq!(reply["already_shortlisted"], true);
        assert_eq!(reply["shortlist"], "Época");
        assert!(
            !state.lock().unwrap().menu_open,
            "menu must be dismissed on no-op"
        );

        // Follow-up remove with Unicode-folded "época" matches "Época" cleanly.
        let rem = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Jogador Sintetico",
                "action": "remove",
                "shortlist": "época",
                "apply": true,
            }),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlist_manage", &rem);
        assert_eq!(rem["changed"], true);
        assert_eq!(rem["shortlist"], "Época");

        // 2. Player is already on multiple shortlists ["Época", "ListaC"] while "ListaB" is in Add.
        {
            let mut st = state.lock().unwrap();
            st.add_lists = Some(vec!["ListaB".to_string()]);
            st.remove_entry = Some((
                "Retirar da Lista Preferencial".to_string(),
                vec!["Época".to_string(), "ListaC".to_string()],
            ));
        }
        let reply = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Jogador Sintetico",
                "action": "add",
                "shortlist": "época",
                "apply": true,
            }),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
        assert_eq!(reply["changed"], false);
        assert_eq!(reply["already_shortlisted"], true);
        assert_eq!(reply["shortlist"], "Época");
        assert!(
            !state.lock().unwrap().menu_open,
            "menu must be dismissed after multi-remove check"
        );

        // 3. Player is on ALL shortlists (add_lists = None, multi-remove SUB1):
        //    add("época") -> already_shortlisted: true; add("Missing") -> InvalidArgument!
        state.lock().unwrap().add_lists = None;
        let reply = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Jogador Sintetico",
                "action": "add",
                "shortlist": "época",
                "apply": true,
            }),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
        assert_eq!(reply["changed"], false);
        assert_eq!(reply["already_shortlisted"], true);
        assert_eq!(reply["shortlist"], "Época");
        assert!(!state.lock().unwrap().menu_open);

        let err = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Jogador Sintetico",
                "action": "add",
                "shortlist": "NaoExiste",
                "apply": true,
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        assert!(!state.lock().unwrap().menu_open);
    }

    #[test]
    fn pick_unique_shortlist_refuses_disabled_row_and_folds_unicode() {
        let mk = |label: &str, enabled: bool| SubmenuRow {
            label: label.to_string(),
            label_el: Element::parse(&json!({
                "path": "0/fe/1/0/label",
                "name": "text",
                "text": label,
                "shown": true,
                "enabled": enabled,
            })),
            child_dd: None,
            enabled,
        };
        let rows = vec![mk("Época 27", true), mk("Bloqueada", false)];
        let matched = pick_unique_shortlist(&rows, "época 27", "test").unwrap();
        assert_eq!(matched.label, "Época 27");

        let err = pick_unique_shortlist(&rows, "bloqueada", "test").unwrap_err();
        assert_eq!(err.code, Code::NotConfirmed);
    }

    #[test]
    fn shortlist_manage_batch_validates_inputs_and_dry_run_without_bridge() {
        for bad in [
            json!({ "action": "add" }),
            json!({ "player": "Alpha", "players": ["Beta"], "action": "add" }),
            json!({ "players": [], "action": "add" }),
            json!({ "players": ["   "], "action": "add" }),
            json!({ "players": ["João Silva", "  joão silva "], "action": "add" }),
            json!({ "players": ["Alpha  One", "Alpha One"], "action": "add" }),
            json!({ "players": ["Jorge Silva", "J. Silva"], "action": "add" }),
            json!({ "players": ["Bad\nName"], "action": "add" }),
            json!({ "players": ["x".repeat(201)], "action": "add" }),
            json!({ "players": ["Alpha"], "action": "add", "duration": "   " }),
            json!({ "players": ["Alpha"], "action": "add", "duration": "1\tmonth" }),
            json!({ "players": ["Alpha"], "action": "add", "duration": "d".repeat(201) }),
            json!({ "players": ["Alpha", "Beta"], "action": "move" }),
            json!({
                "players": (0..=MAX_SHORTLIST_BATCH)
                    .map(|i| format!("Player {i}"))
                    .collect::<Vec<_>>(),
                "action": "add",
            }),
        ] {
            let err = crate::engine::execute("game_shortlist_manage", &bad).unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument, "case: {bad}");
        }

        // Batch dry-run succeeds without any bridge running and reports planned_count.
        let preview = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "players": ["  Alpha One ", "Beta Two"],
                "action": "add",
                "shortlist": "Targets",
                "duration": "3 months",
            }),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlist_manage", &preview);
        assert_eq!(preview["dry_run"], true);
        assert_eq!(preview["applied"], false);
        assert_eq!(preview["batch"], true);
        assert_eq!(preview["action"], "add");
        assert_eq!(preview["planned_count"], 2);
        assert_eq!(preview["players"], json!(["Alpha One", "Beta Two"]));
        assert_eq!(preview["shortlist"], "Targets");
        assert_eq!(preview["duration"], "3 months");
        assert!(preview["next_step"].as_str().unwrap().contains("expect: 2"));

        let rem_preview = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "players": ["Alpha One"],
                "action": "remove",
                "shortlist": "Targets",
            }),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlist_manage", &rem_preview);
        assert_eq!(rem_preview["planned_count"], 1);
        assert!(rem_preview.get("duration").is_none());
    }

    #[test]
    fn shortlist_manage_batch_enforces_expect_and_live_match_guards() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        };

        let live_match = Arc::new(AtomicBool::new(false));
        let ui_calls = Arc::new(AtomicUsize::new(0));
        let lm = live_match.clone();
        let calls = ui_calls.clone();
        let srv = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let reply = match req["op"].as_str().unwrap() {
                "game_state" => json!({
                    "phase": if lm.load(Ordering::SeqCst) { "in_match" } else { "in_game" },
                    "is_live_match": lm.load(Ordering::SeqCst),
                    "open_panels": ["PlayerReport"],
                }),
                other => {
                    calls.fetch_add(1, Ordering::SeqCst);
                    panic!("unexpected bridge op {other} before guard refusal");
                }
            };
            json!({ "id": id_of(line), "ok": true, "result": reply }).to_string()
        });
        let _env = BridgeEnv::set(srv.addr());

        // Batch expect mismatch fails closed before any UI lookup or click.
        let err = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "players": ["Alpha One", "Beta Two"],
                "action": "add",
                "apply": true,
                "expect": 3,
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::PreconditionFailed);
        assert_eq!(err.details.as_ref().unwrap()["expected"], 3);
        assert_eq!(err.details.as_ref().unwrap()["actual"], 2);
        assert_eq!(ui_calls.load(Ordering::SeqCst), 0);

        // Single-player expect mismatch also fails closed.
        let err = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "player": "Alpha One",
                "action": "add",
                "apply": true,
                "expect": 2,
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::PreconditionFailed);
        assert_eq!(ui_calls.load(Ordering::SeqCst), 0);

        // Live match refuses batch apply before any UI op.
        live_match.store(true, Ordering::SeqCst);
        let err = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "players": ["Alpha One", "Beta Two"],
                "action": "add",
                "apply": true,
                "expect": 2,
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::PreconditionFailed);
        assert!(err.message.contains("live match"));
        assert_eq!(ui_calls.load(Ordering::SeqCst), 0);
    }

    struct BatchShortlistMock {
        active: String,
        players: std::collections::BTreeMap<String, ShortlistMenuMock>,
        links: Vec<(u64, String)>,
        followed: Vec<String>,
    }

    impl BatchShortlistMock {
        fn elements(&self) -> Vec<Value> {
            use crate::game::ui::fake;
            let mut nodes = self
                .players
                .get(&self.active)
                .map(ShortlistMenuMock::elements)
                .unwrap_or_default();
            for (i, (id, name)) in self.links.iter().enumerate() {
                nodes.push(fake::element(
                    &format!("0/roster/{i}"),
                    Some("player-link"),
                    "SIText",
                    Some(&format!("<link=\"{id}\">{name}</link>")),
                    &["SquadTable"],
                ));
            }
            nodes
        }
    }

    fn start_batch_shortlist_server(
        state: std::sync::Arc<std::sync::Mutex<BatchShortlistMock>>,
    ) -> crate::game::bridge::tests::ScriptedServer {
        use crate::game::bridge::tests::{ScriptedServer, id_of};
        use crate::game::ui::fake;
        ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let op = req["op"].as_str().unwrap();
            let reply = match op {
                "game_state" => {
                    let st = state.lock().unwrap();
                    let mut panels = vec!["PlayerReport"];
                    if st.players.get(&st.active).is_some_and(|p| p.modal_open) {
                        panels.push("GenericModalDialog");
                    }
                    json!({ "is_live_match": false, "open_panels": panels })
                }
                "ui_find" => {
                    let nodes = state.lock().unwrap().elements();
                    fake::find(&nodes, &req)
                }
                "ui_press" => {
                    let mut st = state.lock().unwrap();
                    if let Some(link_id) = req.get("link").and_then(Value::as_u64) {
                        let target = st
                            .links
                            .iter()
                            .find(|(id, _)| *id == link_id)
                            .map(|(_, name)| name.clone())
                            .expect("known player link id");
                        st.followed.push(target.clone());
                        st.active = target;
                        return json!({ "id": id_of(line), "ok": true, "result": { "pressed": true } }).to_string();
                    }
                    let path = req["path"].as_str().unwrap().to_string();
                    let active = st.active.clone();
                    let p = st.players.get_mut(&active).expect("active player");
                    p.pressed.push(path.clone());
                    if path == "0/report/tabs/transfer" {
                        p.menu_open = !p.menu_open;
                        p.sub1_kind = None;
                        p.sub2_open = false;
                    } else if path.starts_with("0/fe/0/") && path.ends_with("/child") {
                        let idx: usize = path
                            .strip_prefix("0/fe/0/")
                            .unwrap()
                            .strip_suffix("/child")
                            .unwrap()
                            .parse()
                            .unwrap();
                        let mut kinds = Vec::new();
                        if p.add_lists.is_some() {
                            kinds.push("add");
                        }
                        if p.move_lists.is_some() {
                            kinds.push("move");
                        }
                        if p.remove_entry
                            .as_ref()
                            .is_some_and(|(_, ls)| !ls.is_empty())
                        {
                            kinds.push("remove");
                        }
                        p.sub1_kind = kinds.get(idx).copied();
                        p.sub2_open = false;
                    } else if path.starts_with("0/fe/0/") && path.ends_with("/label") {
                        p.menu_open = false;
                        if p.remove_triggers_modal {
                            p.modal_open = true;
                        }
                    } else if path.starts_with("0/fe/1/") && path.ends_with("/child") {
                        p.sub2_open = true;
                    } else if path.starts_with("0/fe/1/") && path.ends_with("/label") {
                        let was_remove = p.sub1_kind == Some("remove");
                        p.menu_open = false;
                        p.sub1_kind = None;
                        if was_remove && p.remove_triggers_modal {
                            p.modal_open = true;
                        }
                    } else if path.starts_with("0/fe/2/") {
                        p.menu_open = false;
                        p.sub1_kind = None;
                        p.sub2_open = false;
                    } else if path == "0/modal/yes" {
                        p.modal_open = false;
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": reply }).to_string()
        })
    }

    #[test]
    fn shortlist_manage_batch_add_move_remove_in_en_and_pt() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::collections::BTreeMap;
        use std::sync::{Arc, Mutex};

        for (pt, p1, p2, p3, list_a, list_b, dur_in, dur_out) in [
            (
                false,
                "Alpha Striker",
                "Beta Winger",
                "Gamma Keeper",
                "AlphaList",
                "BetaList",
                "3 months",
                "3 Months",
            ),
            (
                true,
                "Avancado Alfa",
                "Extremo Beta",
                "Guarda Gama",
                "Alvos A",
                "Alvos B",
                "3 meses",
                "3 Meses",
            ),
        ] {
            let mut players = BTreeMap::new();
            let mk = |name: &str, add: Option<Vec<&str>>, rem: Option<(String, Vec<&str>)>| {
                ShortlistMenuMock {
                    pt,
                    player: name.to_string(),
                    add_lists: add.map(|v| v.into_iter().map(String::from).collect()),
                    move_lists: Some(vec![(list_b.to_string(), true)]),
                    remove_entry: rem.map(|(l, v)| (l, v.into_iter().map(String::from).collect())),
                    remove_triggers_modal: true,
                    menu_open: false,
                    sub1_kind: None,
                    sub2_open: false,
                    modal_open: false,
                    pressed: Vec::new(),
                }
            };
            // p1 & p3 can be added to list_a; p2 is already on list_a.
            let rem_single = if pt {
                format!("Retirar da Lista Preferencial ({list_a})")
            } else {
                format!("Remove From Shortlist ({list_a})")
            };
            players.insert(p1.into(), mk(p1, Some(vec![list_a, list_b]), None));
            players.insert(
                p2.into(),
                mk(p2, Some(vec![list_b]), Some((rem_single.clone(), vec![]))),
            );
            players.insert(p3.into(), mk(p3, Some(vec![list_a, list_b]), None));

            let state = Arc::new(Mutex::new(BatchShortlistMock {
                active: p1.to_string(),
                players,
                links: vec![(101, p1.into()), (102, p2.into()), (103, p3.into())],
                followed: Vec::new(),
            }));
            let srv = start_batch_shortlist_server(state.clone());
            let _env = BridgeEnv::set(srv.addr());

            // 1. Batch add across 3 players (2 changed + 1 already_shortlisted no-op).
            let reply = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "players": [p1, p2, p3],
                    "action": "add",
                    "shortlist": list_a.to_lowercase(),
                    "duration": dur_in,
                    "apply": true,
                    "expect": 3,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &reply);
            assert_eq!(reply["changed"], true);
            assert_eq!(reply["batch"], true);
            assert_eq!(reply["action"], "add");
            assert_eq!(reply["requested_count"], 3);
            assert_eq!(reply["changed_count"], 2);
            assert_eq!(reply["unchanged_count"], 1);
            assert_eq!(reply["shortlist"], list_a);
            assert_eq!(reply["duration"], dur_out);
            let items = reply["results"].as_array().unwrap();
            assert_eq!(items.len(), 3);
            assert_eq!(items[0]["changed"], true);
            assert_eq!(items[0]["requested_player"], p1);
            assert_eq!(items[1]["changed"], false);
            assert_eq!(items[1]["already_shortlisted"], true);
            assert_eq!(items[2]["changed"], true);
            assert_eq!(items[2]["requested_player"], p3);
            // p1 was already open; p2 and p3 were followed.
            assert_eq!(state.lock().unwrap().followed, vec![p2, p3]);

            // 2. Batch move p1 and p3 to list_b.
            let moved = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "players": [p1, p3],
                    "action": "move",
                    "shortlist": list_b,
                    "duration": dur_in,
                    "apply": true,
                    "expect": 2,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &moved);
            assert_eq!(moved["changed"], true);
            assert_eq!(moved["batch"], true);
            assert_eq!(moved["action"], "move");
            assert_eq!(moved["changed_count"], 2);
            assert_eq!(moved["unchanged_count"], 0);
            assert_eq!(moved["shortlist"], list_b);
            assert_eq!(moved["duration"], dur_out);

            // 3. Batch remove p1 and p3 from list_b with modal confirmation.
            {
                let mut st = state.lock().unwrap();
                let rem_b = if pt {
                    format!("Retirar da Lista Preferencial ({list_b})")
                } else {
                    format!("Remove From Shortlist ({list_b})")
                };
                for name in [p1, p3] {
                    let p = st.players.get_mut(name).unwrap();
                    p.remove_entry = Some((rem_b.clone(), vec![]));
                }
            }
            let removed = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "players": [p1, p3],
                    "action": "remove",
                    "shortlist": list_b,
                    "apply": true,
                    "expect": 2,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &removed);
            assert_eq!(removed["changed"], true);
            assert_eq!(removed["batch"], true);
            assert_eq!(removed["action"], "remove");
            assert_eq!(removed["changed_count"], 2);
            assert_eq!(removed["shortlist"], list_b);
            assert!(removed.get("duration").is_none());
            for item in removed["results"].as_array().unwrap() {
                assert_eq!(item["dialog_confirmed"], true);
            }

            // 4. All-no-op batch (changed_count == 0) omits top-level duration.
            let noop = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "players": [p2],
                    "action": "add",
                    "shortlist": list_a,
                    "duration": dur_in,
                    "apply": true,
                    "expect": 1,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &noop);
            assert_eq!(noop["changed"], false);
            assert_eq!(noop["changed_count"], 0);
            assert_eq!(noop["unchanged_count"], 1);
            assert!(noop.get("duration").is_none());

            // 5. Batch move where destination has no duration submenu (duration: null) omits top-level duration.
            {
                let mut st = state.lock().unwrap();
                for name in [p1, p3] {
                    st.players.get_mut(name).unwrap().move_lists =
                        Some(vec![(list_b.to_string(), false)]);
                }
            }
            let moved_no_dur = crate::engine::execute(
                "game_shortlist_manage",
                &json!({
                    "players": [p1, p3],
                    "action": "move",
                    "shortlist": list_b,
                    "duration": dur_in,
                    "apply": true,
                    "expect": 2,
                }),
            )
            .unwrap();
            crate::tools::assert_reply_declared("game_shortlist_manage", &moved_no_dur);
            assert_eq!(moved_no_dur["changed"], true);
            assert_eq!(moved_no_dur["changed_count"], 2);
            assert!(moved_no_dur.get("duration").is_none());
        }
    }

    #[test]
    fn shortlist_manage_batch_stops_fail_fast_and_reports_partial_progress() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::collections::BTreeMap;
        use std::sync::{Arc, Mutex};

        let mut players = BTreeMap::new();
        players.insert(
            "Player One".into(),
            ShortlistMenuMock {
                pt: false,
                player: "Player One".into(),
                add_lists: Some(vec!["Targets".into(), "Backup".into()]),
                move_lists: None,
                remove_entry: None,
                remove_triggers_modal: false,
                menu_open: false,
                sub1_kind: None,
                sub2_open: false,
                modal_open: false,
                pressed: Vec::new(),
            },
        );
        players.insert(
            "Player Two".into(),
            ShortlistMenuMock {
                pt: false,
                player: "Player Two".into(),
                // Targets is absent here, so Player Two fails with InvalidArgument + available_shortlists.
                add_lists: Some(vec!["OtherList".into(), "Backup".into()]),
                move_lists: None,
                remove_entry: None,
                remove_triggers_modal: false,
                menu_open: false,
                sub1_kind: None,
                sub2_open: false,
                modal_open: false,
                pressed: Vec::new(),
            },
        );
        players.insert(
            "Player Three".into(),
            ShortlistMenuMock {
                pt: false,
                player: "Player Three".into(),
                add_lists: Some(vec!["Targets".into(), "Backup".into()]),
                move_lists: None,
                remove_entry: None,
                remove_triggers_modal: false,
                menu_open: false,
                sub1_kind: None,
                sub2_open: false,
                modal_open: false,
                pressed: Vec::new(),
            },
        );

        let state = Arc::new(Mutex::new(BatchShortlistMock {
            active: "Player One".into(),
            players,
            links: vec![
                (201, "Player One".into()),
                (202, "Player Two".into()),
                (203, "Player Three".into()),
            ],
            followed: Vec::new(),
        }));
        let srv = start_batch_shortlist_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());

        let err = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "players": ["Player One", "Player Two", "Player Three"],
                "action": "add",
                "shortlist": "Targets",
                "apply": true,
                "expect": 3,
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        assert!(!err.retryable);
        let details = err.details.expect("batch failure details");
        assert_eq!(details["batch"], true);
        assert_eq!(details["failed_index"], 1);
        assert_eq!(details["failed_player"], "Player Two");
        assert_eq!(details["completed_count"], 1);
        assert_eq!(details["changed_count"], 1);
        assert_eq!(details["unchanged_count"], 0);
        assert_eq!(details["completed"].as_array().unwrap().len(), 1);
        assert_eq!(details["completed"][0]["player"], "Player One");
        assert_eq!(details["remaining"], json!(["Player Three"]));
        assert_eq!(
            details["cause_details"]["available_shortlists"],
            json!(["OtherList", "Backup"])
        );
        assert!(err.next_step.contains("details.failed_player"));
        assert!(err.next_step.contains("details.remaining"));
        // Player Three must never be opened after Player Two failed.
        {
            let st = state.lock().unwrap();
            assert_eq!(st.followed, vec!["Player Two"]);
            assert!(!st.players["Player Two"].menu_open);
            assert!(st.players["Player Three"].pressed.is_empty());
        }

        // Index-0 failure reports completed_count: 0, remaining of 2, and preserves retryability.
        let err0 = crate::engine::execute(
            "game_shortlist_manage",
            &json!({
                "players": ["Player Two", "Player One", "Player Three"],
                "action": "add",
                "shortlist": "Targets",
                "apply": true,
                "expect": 3,
            }),
        )
        .unwrap_err();
        assert_eq!(err0.code, Code::InvalidArgument);
        assert!(!err0.retryable);
        let d0 = err0.details.expect("index-0 failure details");
        assert_eq!(d0["failed_index"], 0);
        assert_eq!(d0["failed_player"], "Player Two");
        assert_eq!(d0["completed_count"], 0);
        assert_eq!(d0["remaining"], json!(["Player One", "Player Three"]));
    }

    #[test]
    fn pick_planner_season_tab_uses_left_tab_buttons_ignoring_pitch_column_tabs() {
        let mk = |path: &str, anc: &[&str]| {
            Element::parse(&json!({
                "type": "SIButton",
                "path": path,
                "shown": true,
                "ancestors": anc,
            }))
        };
        let buttons = vec![
            mk(
                "0/left/0",
                &["TabButtons", "Left", "Content", "ClubVariant"],
            ),
            mk(
                "0/left/1",
                &["TabButtons", "Left", "Content", "ClubVariant"],
            ),
            mk(
                "0/left/2",
                &["TabButtons", "Left", "Content", "ClubVariant"],
            ),
            mk(
                "0/pitch/0",
                &["TabButtons", "MainContent", "Content", "PitchColumn"],
            ),
            mk(
                "0/pitch/1",
                &["TabButtons", "MainContent", "Content", "PitchColumn"],
            ),
            mk(
                "0/pitch/2",
                &["TabButtons", "MainContent", "Content", "PitchColumn"],
            ),
        ];
        assert_eq!(
            pick_planner_season_tab(&buttons, &[], 0, &["época actual"])
                .unwrap()
                .path,
            "0/left/0"
        );
        assert_eq!(
            pick_planner_season_tab(&buttons, &[], 1, &["próxima época"])
                .unwrap()
                .path,
            "0/left/1"
        );
        assert_eq!(
            pick_planner_season_tab(&buttons, &[], 2, &["época seguinte"])
                .unwrap()
                .path,
            "0/left/2"
        );
    }

    #[test]
    fn parse_assignments_reads_summary_structurally_under_left_panel() {
        let elements = vec![
            Element::parse(&json!({
                "path": "0/1",
                "name": "text",
                "text": "Affectations actives (9)",
                "shown": true,
                "ancestors": ["LeftPanel", "Frame", "RecruitmentScoutAssignmentsTable"]
            })),
            Element::parse(&json!({
                "path": "0/2",
                "name": "primary-text",
                "text": "Patrick Dippel",
                "shown": true,
                "ancestors": ["Row"]
            })),
            Element::parse(&json!({
                "path": "0/3",
                "name": "scout-job-text",
                "text": "Recruteur",
                "shown": true,
                "ancestors": ["Row"]
            })),
        ];
        let parsed = parse_assignments(&elements);
        assert_eq!(parsed["summary"], json!("Affectations actives (9)"));
        assert_eq!(parsed["scouts_count"], json!(1));
        assert_eq!(parsed["scouts"][0]["name"], json!("Patrick Dippel"));
        assert_eq!(parsed["scouts"][0]["role"], json!("Recruteur"));
    }

    #[test]
    fn delete_focus_rejects_missing_name_and_index_before_bridge() {
        let err = scouting_focus_manage(&json!({ "action": "delete" })).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
    }

    #[test]
    fn buttons_by_event_matches_focus_remove_event_and_untyped_plugin_context() {
        let btns = vec![
            Element::parse(&json!({
                "path": "0/card/right/0/edit",
                "name": "edit-btn",
                "shown": true,
                "enabled": true,
            })),
            Element::parse(&json!({
                "path": "0/card/right/0/remove",
                "name": "icon-btn",
                "shown": true,
                "enabled": true,
            })),
            Element::parse(&json!({
                "path": "0/card/right/1/remove",
                "name": "trash-icon",
                "shown": true,
                "enabled": true,
            })),
        ];
        let reply = json!({
            "items": [
                {
                    "path": "0/card/right/0/remove",
                    "events": [{ "type": "EventToPluginContext", "event_name": "EventFmxRecruitmentFocusRemove" }]
                },
                {
                    "path": "0/card/right/1/remove",
                    "events": [{ "type": "EventToPluginContext" }]
                }
            ]
        });
        let (exact, ctx) = buttons_by_event_from(&reply, &btns, &FOCUS_REMOVE_EVENTS);
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].path, "0/card/right/0/remove");
        assert_eq!(ctx.len(), 1);
        assert_eq!(ctx[0].path, "0/card/right/1/remove");
    }

    #[test]
    fn delete_focus_dry_run_and_confirmed_via_mock_bridge() {
        use std::sync::{Arc, Mutex};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        #[derive(Default)]
        struct State {
            pressed: Vec<String>,
            modal_open: bool,
            focus_deleted: bool,
        }

        let state = Arc::new(Mutex::new(State::default()));
        let state_srv = state.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let op = req["op"].as_str().unwrap();
            let mut st = state_srv.lock().unwrap();
            let result = match op {
                "game_state" => {
                    let mut panels = vec![ASSIGNMENTS_CARD];
                    if st.modal_open {
                        panels.push("GenericModalDialog");
                    }
                    json!({ "open_panels": panels })
                }
                "ui_find" => {
                    let name = req.get("name").and_then(Value::as_str);
                    let kind = req.get("type").and_then(Value::as_str);
                    let under = req.get("under").and_then(Value::as_str).unwrap_or("");
                    let mut matches = Vec::new();
                    if name == Some(ASSIGNMENTS_CARD) {
                        matches.push(json!({
                            "path": "0/card",
                            "name": ASSIGNMENTS_CARD,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if name == Some("GenericModalDialog") && st.modal_open {
                        matches.push(json!({
                            "path": "0/modal",
                            "name": "GenericModalDialog",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/modal" && kind == Some("SIText") && st.modal_open {
                        matches.push(json!({
                            "path": "0/modal/title",
                            "name": "dialog-title",
                            "text": "Remover Foco de Recrutamento",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/modal/desc",
                            "name": "dialog-description",
                            "text": "Tem a certeza que quer eliminar o foco Portugal?",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/modal/confirm",
                            "name": "label",
                            "text": "Confirmar",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/card" && kind == Some("SIText") {
                        matches.push(json!({
                            "path": "0/card/left/0/name",
                            "name": "primary-text",
                            "text": "Patrick Dippel",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["LeftPanel", "Row"],
                        }));
                        matches.push(json!({
                            "path": "0/card/left/0/job",
                            "name": "scout-job-text",
                            "text": "Olheiro",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["LeftPanel", "Row"],
                        }));
                        if !st.focus_deleted {
                            matches.push(json!({
                                "path": "0/card/right/focus/0/title",
                                "name": "text",
                                "text": "Portugal",
                                "shown": true,
                                "enabled": true,
                                "ancestors": ["RightPanel", "FocusRow"],
                            }));
                        }
                    } else if under == "0/card" && kind == Some("SIButton") && !st.focus_deleted {
                        matches.push(json!({
                            "path": "0/card/right/focus/0/remove-btn",
                            "name": "icon-button",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["RightPanel", "FocusRow"],
                        }));
                    }
                    json!({ "matches": matches })
                }
                "ui_bindings" => {
                    let items: Vec<Value> = req["paths"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(|path| {
                            let events = if path == "0/card/right/focus/0/remove-btn" {
                                json!([{
                                    "type": "EventToPluginContext",
                                    "event_name": "EventFmxRecruitmentFocusRemove"
                                }])
                            } else {
                                json!([])
                            };
                            json!({ "path": path, "events": events })
                        })
                        .collect();
                    json!({ "items": items })
                }
                "ui_press" => {
                    let path = req["path"].as_str().unwrap_or("").to_string();
                    st.pressed.push(path.clone());
                    if path == "0/card/right/focus/0/remove-btn" {
                        st.modal_open = true;
                    } else if path == "0/modal/confirm" {
                        st.modal_open = false;
                        st.focus_deleted = true;
                    }
                    json!({ "via": "SIButton.Invoke" })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Dry-run: presses nothing and reports preview.
        let preview = scouting_focus_manage(&json!({
            "action": "delete",
            "name": "Portugal",
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(preview["deleted"], json!(false));
        assert_eq!(preview["confirmed"], json!(false));
        assert_eq!(preview["action"], json!("delete"));
        assert_eq!(preview["scout"], json!("Patrick Dippel"));
        assert_eq!(preview["focus"], json!("Portugal"));
        assert_eq!(preview["button_enabled"], json!(true));
        assert!(state.lock().unwrap().pressed.is_empty());

        // 2. Confirmed delete: presses EventFmxRecruitmentFocusRemove button, confirms modal,
        //    verifies focus disappears.
        let deleted = scouting_focus_manage(&json!({
            "action": "delete",
            "name": "Portugal",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(deleted["deleted"], json!(true));
        assert_eq!(deleted["confirmed"], json!(true));
        assert_eq!(deleted["action"], json!("delete"));
        assert_eq!(deleted["scout"], json!("Patrick Dippel"));
        assert_eq!(deleted["focus"], json!("Portugal"));
        assert_eq!(deleted["dialog_confirmed"], json!(true));
        assert_eq!(
            state.lock().unwrap().pressed,
            vec![
                "0/card/right/focus/0/remove-btn".to_string(),
                "0/modal/confirm".to_string(),
            ]
        );
    }

    #[test]
    fn agent_offers_read_and_manage_dismiss_flow() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        #[derive(Default)]
        struct State {
            dismissed: bool,
            pressed: Vec<String>,
        }
        let state = std::sync::Arc::new(std::sync::Mutex::new(State::default()));
        let state_cb = std::sync::Arc::clone(&state);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let op = req["op"].as_str().unwrap_or("");
            let mut st = state_cb.lock().unwrap();
            let result = match op {
                "game_state" => json!({
                    "phase": "in_game",
                    "open_panels": ["RecruitmentScreen", AGENT_OFFERS_CARD],
                }),
                "open_tab" | "open_secondary_tab" => json!({ "dispatched": true }),
                "ui_find" => {
                    let name = req["name"].as_str();
                    let kind = req["type"].as_str();
                    let under = req["under"].as_str().unwrap_or("");
                    let mut matches = Vec::new();
                    if name == Some(AGENT_OFFERS_CARD) {
                        matches.push(json!({
                            "path": "0/offers",
                            "name": AGENT_OFFERS_CARD,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if name == Some("FullScreenItem") && under == "0/offers" {
                        matches.push(json!({
                            "path": "0/offers/item0",
                            "name": "FullScreenItem",
                            "shown": true,
                            "enabled": true,
                        }));
                        if !st.dismissed {
                            matches.push(json!({
                                "path": "0/offers/item1",
                                "name": "FullScreenItem",
                                "shown": true,
                                "enabled": true,
                            }));
                        }
                    } else if kind == Some("SIText") && under == "0/offers/item0" {
                        matches.extend([
                            json!({"path": "0/offers/item0/p", "name": "primary-text", "type": "SIText", "text": "<link=\"0\">Rodrigo Andrade</link>", "shown": true, "enabled": true, "ancestors": ["player-name-button-template", "FullScreen"]}),
                            json!({"path": "0/offers/item0/pos", "name": "text", "type": "SIText", "text": "MD, M (C)", "shown": true, "enabled": true, "ancestors": ["FullScreen"]}),
                            json!({"path": "0/offers/item0/c", "name": "primary-text", "type": "SIText", "text": "<link=\"0\">Marítimo</link>", "shown": true, "enabled": true, "ancestors": ["CellButton", "FullScreen"]}),
                            json!({"path": "0/offers/item0/r", "name": "text", "type": "SIText", "text": "18", "shown": true, "enabled": true, "ancestors": ["FullScreen"]}),
                            json!({"path": "0/offers/item0/rl", "name": null, "type": "SIText", "text": "Formidável", "shown": true, "enabled": true, "ancestors": ["FullScreen"]}),
                            json!({"path": "0/offers/item0/v", "name": "val", "type": "SIText", "text": "950m €", "shown": true, "enabled": true, "ancestors": ["transfer-value-frame", "FullScreen"]}),
                            json!({"path": "0/offers/item0/w", "name": "wage", "type": "SIText", "text": "2,3m € p/s", "shown": true, "enabled": true, "ancestors": ["estimated-wage-frame", "FullScreen"]}),
                            json!({"path": "0/offers/item0/s", "name": "st", "type": "SIText", "text": "Listado", "shown": true, "enabled": true, "ancestors": ["status-frame", "FullScreen"]}),
                            json!({"path": "0/offers/item0/k", "name": "scoutknowledge", "type": "SIText", "text": "Conhecimento mínimo", "shown": true, "enabled": true, "ancestors": ["knowledge-frame", "FullScreen"]}),
                        ]);
                    } else if kind == Some("SIText") && under == "0/offers/item1" {
                        matches.extend([
                            json!({"path": "0/offers/item1/p", "name": "primary-text", "type": "SIText", "text": "<link=\"0\">Fábio Martins</link>", "shown": true, "enabled": true, "ancestors": ["player-name-button-template", "FullScreen"]}),
                            json!({"path": "0/offers/item1/pos", "name": "text", "type": "SIText", "text": "M/MO (E)", "shown": true, "enabled": true, "ancestors": ["FullScreen"]}),
                            json!({"path": "0/offers/item1/r", "name": "text", "type": "SIText", "text": "11", "shown": true, "enabled": true, "ancestors": ["FullScreen"]}),
                            json!({"path": "0/offers/item1/rl", "name": null, "type": "SIText", "text": "Último recurso", "shown": true, "enabled": true, "ancestors": ["FullScreen"]}),
                        ]);
                    } else if name == Some("button-secondary-leading-icon")
                        && (under == "0/offers/item0" || under == "0/offers/item1")
                    {
                        matches.push(json!({
                            "path": format!("{under}/dismiss"),
                            "name": "button-secondary-leading-icon",
                            "type": "SIButton",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if kind == Some("SIButton") && under == "0/offers" {
                        matches.push(json!({
                            "path": "0/offers/discard-all",
                            "name": "SIButton",
                            "type": "SIButton",
                            "shown": true,
                            "enabled": false,
                            "ancestors": ["discard-all-button"],
                        }));
                    }
                    json!({ "matches": matches })
                }
                "ui_press" => {
                    let path = req["path"].as_str().unwrap_or("").to_string();
                    st.pressed.push(path.clone());
                    if path == "0/offers/item1/dismiss" {
                        st.dismissed = true;
                    }
                    json!({ "via": "SIButton.Invoke" })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Read all offers.
        let read = agent_offers_read(&json!({})).unwrap();
        assert_eq!(read["count"], json!(2));
        assert_eq!(read["discard_all_enabled"], json!(false));
        assert_eq!(read["offers"][0]["player"], json!("Rodrigo Andrade"));
        assert_eq!(read["offers"][0]["club"], json!("Marítimo"));
        assert_eq!(read["offers"][0]["rating"], json!("18"));
        assert_eq!(read["offers"][0]["estimated_value"], json!("950m €"));
        assert_eq!(read["offers"][1]["player"], json!("Fábio Martins"));
        assert_eq!(read["offers"][1]["club"], json!(null));

        // 2. Dry-run dismiss presses nothing.
        let preview = agent_offers_manage(&json!({
            "action": "dismiss",
            "player": "Fábio Martins",
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(preview["dismissed"], json!(false));
        assert_eq!(preview["confirmed"], json!(false));
        assert!(state.lock().unwrap().pressed.is_empty());

        // 3. Confirmed dismiss presses item1's trash button and reads back remaining count.
        let done = agent_offers_manage(&json!({
            "action": "dismiss",
            "player": "Fábio Martins",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(done["dismissed"], json!(true));
        assert_eq!(done["confirmed"], json!(true));
        assert_eq!(done["count_before"], json!(2));
        assert_eq!(done["count_after"], json!(1));
        assert_eq!(
            state.lock().unwrap().pressed,
            vec!["0/offers/item1/dismiss".to_string()]
        );
    }

    #[test]
    fn player_search_parses_free_agents_and_loan_rows() {
        let mk = |name: Option<&str>, text: &str, ancestors: &[&str]| -> Element {
            Element::parse(&json!({
                "path": "0/ps/x",
                "name": name,
                "type": "SIText",
                "text": text,
                "shown": true,
                "enabled": true,
                "ancestors": ancestors,
            }))
        };
        let texts = vec![
            mk(None, "JL", &["pc-button"]),
            mk(
                Some("primary-text"),
                "<link=\"0\">Renzo Saravia</link>",
                &["player-name-button-template"],
            ),
            mk(Some("text"), "D (D)", &["View"]),
            mk(Some("text"), "33", &["View"]),
            mk(Some("text"), "0 €", &["View"]),
            mk(None, "N/D", &["View"]),
            mk(Some("text"), "15", &["View"]),
            mk(None, "Emp", &["pc-button"]),
            mk(
                Some("primary-text"),
                "<link=\"0\">Mateo Tanlongo</link>",
                &["player-name-button-template"],
            ),
            mk(Some("primary-text"), "Sporting CP", &["CellButton"]),
            mk(Some("text"), "M (C)", &["View"]),
            mk(Some("text"), "22", &["View"]),
            mk(Some("text"), "85m € - 850m €", &["View"]),
            mk(Some("text"), "6,25m € p/s", &["View"]),
        ];
        let rows = parse_player_search_rows(&texts, 10);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["name"], json!("Renzo Saravia"));
        assert_eq!(rows[0]["status"], json!("JL"));
        assert_eq!(rows[0]["club"], json!(null));
        assert_eq!(rows[0]["position"], json!("D (D)"));
        assert_eq!(rows[0]["age"], json!(33));
        assert_eq!(rows[0]["estimated_value"], json!("0 €"));
        assert_eq!(rows[0]["recommendation"], json!(15));
        assert_eq!(rows[1]["name"], json!("Mateo Tanlongo"));
        assert_eq!(rows[1]["club"], json!("Sporting CP"));
        assert_eq!(rows[1]["position"], json!("M (C)"));
        assert_eq!(rows[1]["age"], json!(22));
        assert_eq!(rows[1]["estimated_value"], json!("85m € - 850m €"));
        assert_eq!(rows[1]["wage"], json!("6,25m € p/s"));
    }

    #[test]
    fn player_search_filter_parses_wages_and_combines_position_age_and_grade() {
        assert_eq!(parse_wage_lower_bound("1,4m € - 1,7m € p/s"), Some(1400));
        assert_eq!(parse_wage_lower_bound("600 € - 700 € p/s"), Some(600));
        assert_eq!(parse_wage_lower_bound("£2.5K p/w"), Some(2500));
        assert!(position_matches_filter(Some("Central Pragmático"), "CB"));
        assert!(position_matches_filter(Some("Guarda-Redes"), "GK"));
        assert!(position_matches_filter(
            Some("Extremo De Apoio Interior"),
            "W"
        ));
        assert!(!position_matches_filter(Some("Guarda-Redes"), "ST"));

        let filter = PlayerSearchFilter {
            position: Some("CB"),
            min_age: Some(20),
            max_age: Some(28),
            max_wage: Some(3000),
            min_recommendation: Some(15),
            name: None,
        };
        assert!(filter.matches(&json!({
            "name": "Atanas Chernev",
            "position": "Central Pragmático",
            "age": 26,
            "wage": "1,7m € - 2,1m € p/s",
            "recommendation": 18,
        })));
        assert!(!filter.matches(&json!({
            "name": "Too Expensive",
            "position": "Central Pragmático",
            "age": 26,
            "wage": "6m € - 8m € p/s",
            "recommendation": 18,
        })));
        assert!(!filter.matches(&json!({
            "name": "Wrong Position",
            "position": "Guarda-Redes",
            "age": 26,
            "wage": "1,7m € - 2,1m € p/s",
            "recommendation": 18,
        })));
    }

    #[test]
    fn quick_filters_resolve_by_structure_on_full_and_english_menus() {
        // A Portuguese-league menu: every entry in its recorded slot.
        for (slot, name) in QUICK_FILTERS.iter().enumerate() {
            assert_eq!(
                quick_filter_index(name, 15),
                (*name != "all").then_some(slot),
                "{name} on 15"
            );
        }
        // England after Brexit: 13 entries, no EU / non-EU (#178).
        let england = [
            ("transfer_listed", Some(0)),
            ("loan_listed", Some(1)),
            ("no_work_permit", Some(2)),
            ("expired_contract", Some(3)),
            ("expiring_contract", Some(4)),
            ("homegrown", Some(5)),
            ("eu", None),
            ("non_eu", None),
            ("unhappy", Some(6)),
            ("two_footed", Some(7)),
            ("goalkeepers", Some(8)),
            ("defenders", Some(9)),
            ("midfielders", Some(10)),
            ("forwards", Some(11)),
            ("all", None),
        ];
        for (name, want) in england {
            assert_eq!(quick_filter_index(name, 13), want, "{name} on 13");
        }
        // An unrecorded length: only the shared head and tail resolve.
        assert_eq!(quick_filter_index("loan_listed", 14), Some(1));
        assert_eq!(quick_filter_index("all", 14), None);
        assert_eq!(quick_filter_index("two_footed", 14), Some(8));
        assert_eq!(quick_filter_index("homegrown", 14), None);
        assert_eq!(quick_filter_index("non_eu", 14), None);
        assert_eq!(quick_filter_index("all", 5), None);
        assert_eq!(
            quick_filter_canonical("free_agents"),
            Some("expired_contract")
        );
        assert_eq!(quick_filter_canonical("GK"), Some("goalkeepers"));
        assert_eq!(quick_filter_canonical("left_footed"), None);
    }

    /// A scripted `PlayerSearchReport` with an English-league Quick Filters menu (13 entries) and
    /// a Clear Filters button that is disabled until a filter is applied.
    fn player_search_server(
        clear_enabled: bool,
    ) -> (
        crate::game::bridge::tests::ScriptedServer,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        player_search_server_with(clear_enabled, &ENGLAND, 0, true)
    }

    const ENGLAND: [&str; 13] = [
        "Colocado na Lista de Transferências",
        "Colocado na Lista de Empréstimos",
        "Licença de trabalho desnecessária",
        "Contracto Expirado",
        "Contrato a Expirar",
        "Formado Localmente",
        "Descontente",
        "Ambidextro",
        "Guarda-Redes",
        "Defesas",
        "Médios",
        "Avançados",
        "Todos os Jogadores",
    ];

    /// [`player_search_server`] with the entries the menu holds, and how many `ui_find` polls of
    /// the open menu report a shown `FloatingElement` with no children yet (rows not bound).
    fn player_search_server_with(
        clear_enabled: bool,
        labels: &'static [&'static str],
        unbound_polls: usize,
        clear_lands: bool,
    ) -> (
        crate::game::bridge::tests::ScriptedServer,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        use std::sync::{Arc, Mutex};

        use crate::game::bridge::tests::{ScriptedServer, id_of};
        use crate::game::ui::fake;

        let pressed = Arc::new(Mutex::new(Vec::<String>::new()));
        let menu_open = Arc::new(Mutex::new(false));
        let unbound = Arc::new(Mutex::new(unbound_polls));
        let log = pressed.clone();
        let mut active = clear_enabled;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let mut open = menu_open.lock().unwrap();
            let mut clear = fake::element(
                "0/ps/clear/label",
                Some("label"),
                "SIText",
                Some("Limpar"),
                &["clear-filter-enabled"],
            );
            clear["enabled"] = json!(active);
            let mut elements = vec![
                fake::element("0/ps", Some(PLAYER_SEARCH_REPORT), "View", None, &[]),
                clear,
                fake::element(
                    "0/ps/qf/text",
                    None,
                    "SIText",
                    Some("Filtros Rápidos"),
                    &["quick-filters-dropdown"],
                ),
            ];
            // The fully-known subset is empty; the unrestricted UI has visible players.
            if !active {
                for n in 0..25 {
                    elements.push(fake::element(
                        &format!("0/ps/rows/{n}/name"),
                        Some("primary-text"),
                        "SIText",
                        Some(&format!("Visible player {n}")),
                        &["player-name-button-template", "playertable"],
                    ));
                }
            }
            let mut unbound = unbound.lock().unwrap();
            let binding = *open && *unbound > 0;
            if binding && req["name"] == json!(MENU) {
                *unbound -= 1;
            }
            if binding {
                // Shown a frame before its rows bind (#178 review).
                elements.push(fake::element("0/menu", Some(MENU), "View", None, &[]));
            } else if *open {
                let mut menu = fake::element("0/menu", Some(MENU), "View", None, &[]);
                menu["children"] = json!(labels.len());
                elements.push(menu);
                for (i, label) in labels.iter().enumerate() {
                    elements.push(fake::element(
                        &format!("0/menu/{i}"),
                        None,
                        "SIText",
                        Some(label),
                        &[MENU],
                    ));
                }
            }
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    json!({ "open_panels": [RECRUITMENT_SCREEN, PLAYER_SEARCH_REPORT] })
                }
                "ui_find" => fake::find(&elements, &req),
                "ui_press" => {
                    let path = req["path"].as_str().unwrap().to_string();
                    log.lock().unwrap().push(path.clone());
                    if path == "0/ps/clear/label" && !active {
                        return json!({
                            "id": id,
                            "ok": false,
                            "error": "InvalidOperationException: the button is disabled",
                        })
                        .to_string();
                    }
                    if path == "0/ps/clear/label" {
                        active = !clear_lands;
                    } else if path == "0/ps/qf/text" {
                        *open = !*open;
                        if *open {
                            *unbound = unbound_polls;
                        }
                    } else if path.starts_with("0/menu/") {
                        active = true;
                        *open = false;
                    }
                    json!({ "via": "SIButton.Submit" })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id, "ok": true, "result": result }).to_string()
        });
        (server, pressed)
    }

    #[test]
    fn player_search_skips_a_disabled_clear_button() {
        use crate::game::bridge::tests::BridgeEnv;

        let (server, pressed) = player_search_server(false);
        let _env = BridgeEnv::set(server.addr());
        let reply = player_search(&json!({ "quick_filter": "transfer_listed", "limit": 10 }))
            .expect("a disabled Clear Filters button is skipped (#177)");
        assert_eq!(reply["quick_filter"], json!("transfer_listed"));
        assert_eq!(
            reply["quick_filter_label"],
            json!("Colocado na Lista de Transferências")
        );
        assert_eq!(*pressed.lock().unwrap(), vec!["0/ps/qf/text", "0/menu/0"]);
    }

    #[test]
    fn player_search_resolves_english_quick_filters_and_rejects_non_eu() {
        use crate::game::bridge::tests::BridgeEnv;

        let (server, pressed) = player_search_server(true);
        let _env = BridgeEnv::set(server.addr());
        let two = player_search(&json!({ "quick_filter": "two_footed", "limit": 5 })).unwrap();
        assert_eq!(two["quick_filter_label"], json!("Ambidextro"));
        pressed.lock().unwrap().clear();

        let err = player_search(&json!({ "quick_filter": "non_eu", "limit": 5 }))
            .expect_err("England offers no non-EU entry (#178)");
        assert_eq!(err.code, Code::InvalidArgument);
        assert!(err.message.contains("Ambidextro"), "{}", err.message);
        let offered = &err.details.as_ref().unwrap()["offered"];
        assert_eq!(offered.as_array().unwrap().len(), 13);
        // Cleared, opened the menu, closed it again: no entry pressed.
        assert_eq!(
            *pressed.lock().unwrap(),
            vec!["0/ps/clear/label", "0/ps/qf/text", "0/ps/qf/text"]
        );
    }

    #[test]
    fn player_search_waits_for_the_quick_filters_rows_to_bind() {
        use crate::game::bridge::tests::BridgeEnv;

        // The menu is shown with no children for two polls before its rows bind.
        let (server, pressed) = player_search_server_with(false, &ENGLAND, 2, true);
        let _env = BridgeEnv::set(server.addr());
        let reply = player_search(&json!({ "quick_filter": "forwards", "limit": 5 }))
            .expect("an unbound menu is waited for, not misread as an empty one");
        assert_eq!(reply["quick_filter_label"], json!("Avançados"));
        assert_eq!(*pressed.lock().unwrap(), vec!["0/ps/qf/text", "0/menu/11"]);
    }

    #[test]
    fn all_returns_the_unfiltered_visible_table_in_pt_and_en_not_the_last_knowledge_preset() {
        use crate::game::bridge::tests::BridgeEnv;

        // Only the trailing labels are asserted by the live evidence in #238. The other
        // slots deliberately have no meaning here: no menu row should ever be pressed.
        const PT: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "Completa"];
        const EN: [&str; 9] = [
            "1",
            "2",
            "3",
            "4",
            "5",
            "6",
            "7",
            "8",
            "Extensive Knowledge",
        ];
        for menu in [&PT, &EN] {
            let (server, pressed) = player_search_server_with(true, menu, 0, true);
            let _env = BridgeEnv::set(server.addr());
            let err = player_search(&json!({ "quick_filter": "all", "clear": false }))
                .expect_err("do not silently remove active filters");
            assert_eq!(err.code, Code::PreconditionFailed);
            assert!(pressed.lock().unwrap().is_empty());

            let all = player_search(&json!({ "quick_filter": "all" })).unwrap();
            assert_eq!(all["quick_filter"], "all");
            assert!(all["quick_filter_label"].is_null()); // No menu label was pressed.
            assert_eq!(all["quick_filter_resolution"], "unfiltered_report");
            assert_eq!(all["scanned"], 25);
            assert_eq!(all["count"], 25);
            assert_eq!(all["players"][24]["name"], "Visible player 24");
            assert_eq!(*pressed.lock().unwrap(), vec!["0/ps/clear/label"]);

            pressed.lock().unwrap().clear();
            let already_clear =
                player_search(&json!({"quick_filter": "full", "clear": false})).unwrap();
            assert_eq!(already_clear["players"], all["players"]);
            assert!(pressed.lock().unwrap().is_empty()); // Also works on a pristine report.
        }
    }

    #[derive(Copy, Clone, PartialEq)]
    enum SearchBinding {
        Delayed,
        NeedsApply,
        Empty,
        Never,
    }

    #[derive(Copy, Clone, PartialEq)]
    enum FilterAppears {
        BeforeRefresh,
        AfterApply,
    }

    /// The report root and its clear control bind first. A scoped table appears
    /// later; a header scroll, an unrelated player and an unrelated empty message
    /// must never make this database ready. The script does not read a save.
    fn binding_search_fixture(
        pt: bool,
        mode: SearchBinding,
        late_filter: Option<FilterAppears>,
    ) -> (
        crate::game::bridge::tests::ScriptedServer,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        use crate::game::bridge::tests::{ScriptedServer, id_of};
        use crate::game::ui::fake;
        const CARD: &str = "PlayerSearchConditionFiltersCard";
        let pressed = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = pressed.clone();
        let mut polls = 0;
        let mut editing = false;
        let mut applied = false;
        let mut cleared = false;
        let mut rebound = 0;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let op = req["op"].as_str().unwrap();
            if op == "ui_find" && req["name"] == "playertable" {
                polls += 1;
                if applied {
                    rebound += 1;
                }
            }
            let el = fake::element;
            let mut clear = el(
                "0/ps/clear",
                Some("label"),
                "SIText",
                Some(if pt { "Limpar" } else { "Clear" }),
                &["clear-filter-enabled"],
            );
            let active = !cleared
                && match late_filter {
                    Some(FilterAppears::BeforeRefresh) => polls >= 4,
                    Some(FilterAppears::AfterApply) => applied,
                    None => false,
                };
            clear["enabled"] = json!(active);
            let mut ui = vec![
                el("0/ps", Some(PLAYER_SEARCH_REPORT), "View", None, &[]),
                clear,
                el(
                    "0/ps/other/name",
                    Some("primary-text"),
                    "SIText",
                    Some("Not on the player table"),
                    &["player-name-button-template"],
                ),
                el(
                    "0/ps/other/empty",
                    Some("no-items-content"),
                    "SIText",
                    Some("Unrelated notification"),
                    &[],
                ),
            ];
            if mode == SearchBinding::NeedsApply {
                ui.push(el(
                    "0/ps/edit",
                    Some("label"),
                    "SIText",
                    Some(if pt { "Editar Pesquisa" } else { "Edit Search" }),
                    &["button-primary-label", "PersonSearchFiltersBlock"],
                ));
                if editing {
                    ui.push(el("0/card", Some(CARD), "View", None, &[]));
                    ui.push(el(
                        "0/card/apply",
                        Some("label"),
                        "SIText",
                        Some(if pt { "Aplicar" } else { "Apply" }),
                        &[
                            "button-primary-leading-icon-label",
                            "confirm-cancel-buttons",
                        ],
                    ));
                }
            }
            if polls >= 2 {
                ui.push(el("0/ps/table", Some("playertable"), "View", None, &[]));
                ui.push(el(
                    "0/ps/table/header",
                    Some("ScrollView_Headers"),
                    "SIScrollView",
                    None,
                    &["playertable"],
                ));
                ui.push(el(
                    "0/ps/table/body",
                    None,
                    "ScrollView",
                    None,
                    &["playertable"],
                ));
                if mode == SearchBinding::Empty
                    || (mode == SearchBinding::Delayed && polls < 4)
                    || (mode == SearchBinding::NeedsApply && rebound < 3)
                {
                    ui.push(el(
                        "0/ps/table/empty",
                        Some("no-items-content"),
                        "View",
                        None,
                        &["playertable"],
                    ));
                    ui.push(el(
                        "0/ps/table/empty/text",
                        None,
                        "SIText",
                        Some(if pt { "Sem resultados" } else { "No results" }),
                        &["no-items-content"],
                    ));
                }
                if (mode == SearchBinding::Delayed && polls >= 4)
                    || (mode == SearchBinding::NeedsApply && rebound >= 3)
                {
                    for i in 0..25 {
                        let name = match i {
                            0 if active => "Stale filtered row".into(),
                            0 => "Allan Saint-Maximin".into(),
                            1 => "Josh Sargent".into(),
                            n => format!("Visible player {n}"),
                        };
                        ui.push(el(
                            &format!("0/ps/table/body/{i}"),
                            Some("primary-text"),
                            "SIText",
                            Some(&name),
                            &["player-name-button-template"],
                        ));
                    }
                }
            }
            let result = match op {
                "game_state" => {
                    let mut panels = vec![RECRUITMENT_SCREEN, PLAYER_SEARCH_REPORT];
                    if editing {
                        panels.push(CARD);
                    }
                    json!({"open_panels":panels})
                }
                "ui_find" => fake::find(&ui, &req),
                "ui_set_value" => {
                    assert_eq!(req["path"], "0/ps/table/body");
                    json!({"max":0})
                }
                "ui_press" => {
                    let p = req["path"].as_str().unwrap();
                    match p {
                        "0/ps/clear" if active => cleared = true,
                        "0/ps/edit" if !editing && !applied => editing = true,
                        "0/card/apply" if editing => {
                            editing = false;
                            applied = true;
                        }
                        _ => panic!("unexpected press {p}"),
                    }
                    log.lock().unwrap().push(p.to_owned());
                    json!({"via":"SIButton.Submit"})
                }
                _ => panic!("unexpected op {op}"),
            };
            json!({"id":id,"ok":true,"result":result}).to_string()
        });
        (server, pressed)
    }

    #[test]
    fn unfiltered_search_waits_for_the_real_table_or_applies_the_unchanged_query_in_pt_and_en() {
        use crate::game::bridge::tests::BridgeEnv;
        for pt in [true, false] {
            for mode in [SearchBinding::Delayed, SearchBinding::NeedsApply] {
                let (server, pressed) = binding_search_fixture(pt, mode, None);
                let _env = BridgeEnv::set(server.addr());
                let r = player_search(&json!({"quick_filter":"all"})).unwrap();
                assert_eq!(r["count"], 25);
                assert_eq!(r["scanned"], 25);
                assert_eq!(r["players"][0]["name"], "Allan Saint-Maximin");
                assert_eq!(r["players"][1]["name"], "Josh Sargent");
                assert_eq!(r["quick_filter_resolution"], "unfiltered_report");
                let want: &[&str] = if mode == SearchBinding::NeedsApply {
                    &["0/ps/edit", "0/card/apply"]
                } else {
                    &[]
                };
                assert_eq!(pressed.lock().unwrap().as_slice(), want);
            }
        }
    }

    #[test]
    fn wave8_all_carries_the_callers_clear_policy_through_refresh_and_readback() {
        use crate::game::bridge::tests::BridgeEnv;

        for when in [FilterAppears::BeforeRefresh, FilterAppears::AfterApply] {
            for policy in [None, Some(true), Some(false)] {
                let (server, pressed) =
                    binding_search_fixture(true, SearchBinding::NeedsApply, Some(when));
                let _env = BridgeEnv::set(server.addr());
                let mut args = json!({"quick_filter":"all"});
                if let Some(clear) = policy {
                    args["clear"] = json!(clear);
                }
                let result = player_search(&args);
                let actions = pressed.lock().unwrap();
                if policy == Some(false) {
                    assert_eq!(result.unwrap_err().code, Code::PreconditionFailed);
                    let expected: &[&str] = if when == FilterAppears::BeforeRefresh {
                        &[]
                    } else {
                        &["0/ps/edit", "0/card/apply"]
                    };
                    assert_eq!(actions.as_slice(), expected);
                } else {
                    let result = result
                        .expect("omitted clear and explicit true must clear the visible filter");
                    assert_eq!(result["count"], 25);
                    assert_eq!(result["players"][0]["name"], "Allan Saint-Maximin");
                    let expected = if when == FilterAppears::BeforeRefresh {
                        ["0/ps/clear", "0/ps/edit", "0/card/apply"]
                    } else {
                        ["0/ps/edit", "0/card/apply", "0/ps/clear"]
                    };
                    assert_eq!(actions.as_slice(), expected);
                }
            }
        }
    }

    #[test]
    fn unfiltered_search_distinguishes_a_confirmed_empty_table_from_an_unbound_report() {
        use crate::game::bridge::tests::BridgeEnv;
        for mode in [SearchBinding::Empty, SearchBinding::Never] {
            let (server, pressed) = binding_search_fixture(false, mode, None);
            let _env = BridgeEnv::set(server.addr());
            let r = player_search(&json!({"quick_filter":"all"}));
            if mode == SearchBinding::Empty {
                let r = r.unwrap();
                assert_eq!(r["scanned"], 0);
                assert_eq!(r["players"], json!([]));
            } else {
                assert_eq!(r.unwrap_err().code, Code::NotConfirmed);
            }
            assert!(pressed.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn all_does_not_report_success_when_the_filters_do_not_clear() {
        use crate::game::bridge::tests::BridgeEnv;

        let (server, pressed) = player_search_server_with(true, &ENGLAND, 0, false);
        let _env = BridgeEnv::set(server.addr());
        let err = player_search(&json!({"quick_filter": "all"})).unwrap_err();
        assert_eq!(err.code, Code::NotConfirmed);
        assert!(err.message.contains("Clear Filters becoming disabled"));
        assert_eq!(*pressed.lock().unwrap(), vec!["0/ps/clear/label"]);
    }

    #[test]
    fn player_search_reports_a_short_popup_as_not_confirmed() {
        use crate::game::bridge::tests::BridgeEnv;

        const POPUP: [&str; 3] = ["Guardar", "Carregar", "Apagar"];
        let (server, pressed) = player_search_server_with(false, &POPUP, 0, true);
        let _env = BridgeEnv::set(server.addr());
        let err = player_search(&json!({ "quick_filter": "transfer_listed", "limit": 5 }))
            .expect_err("a 3-entry popup is not a Quick Filters menu");
        assert_eq!(err.code, Code::NotConfirmed);
        assert_eq!(err.backend, crate::reply::Backend::GameBridge);
        assert!(err.message.contains("3 entries"), "{}", err.message);
        // Opened, then closed again: no entry pressed.
        assert_eq!(
            *pressed.lock().unwrap(),
            vec!["0/ps/qf/text", "0/ps/qf/text"]
        );
    }

    #[test]
    fn focus_create_presses_the_full_size_create_button() {
        use std::sync::{Arc, Mutex};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake;

        #[derive(Default)]
        struct State {
            pressed: Vec<String>,
            dialog: bool,
            step_two: bool,
        }
        let state = Arc::new(Mutex::new(State::default()));
        let st = state.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut st = st.lock().unwrap();
            // A full-size window: `create-focus-button` shown, the narrow variant absent (#179).
            let mut elements = vec![
                fake::element("0/tool", Some(FOCUS_TOOL), "View", None, &[]),
                fake::element(
                    "0/tool/create",
                    Some("create-focus-button"),
                    "View",
                    None,
                    &[FOCUS_TOOL],
                ),
                fake::element(
                    "0/tool/create/btn",
                    None,
                    "SIButton",
                    None,
                    &["create-focus-button"],
                ),
            ];
            if st.dialog {
                elements.push(fake::element(
                    "0/dlg",
                    Some(FOCUS_DIALOG),
                    "View",
                    None,
                    &[],
                ));
                elements.push(fake::element(
                    "0/dlg/next",
                    None,
                    "SIButton",
                    None,
                    &["NextButton"],
                ));
                if st.step_two {
                    elements.push(fake::element(
                        "0/dlg/confirm",
                        None,
                        "SIButton",
                        None,
                        &["ConfirmButtonVisible"],
                    ));
                }
            }
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec![RECRUITMENT_SCREEN, FOCUS_TOOL];
                    if st.dialog {
                        panels.push(FOCUS_DIALOG);
                    }
                    json!({ "open_panels": panels })
                }
                "ui_find" => fake::find(&elements, &req),
                "ui_press" => {
                    let path = req["path"].as_str().unwrap().to_string();
                    match path.as_str() {
                        "0/tool/create/btn" => st.dialog = true,
                        "0/dlg/next" => st.step_two = true,
                        "0/dlg/confirm" => st.dialog = false,
                        _ => {}
                    }
                    st.pressed.push(path);
                    json!({ "via": "SIButton.Submit" })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        let reply = scouting_focus_manage(&json!({ "action": "create", "apply": true }))
            .expect("the full-size create button is found (#179)");
        assert_eq!(reply["action"], json!("create"));
        assert_eq!(
            state.lock().unwrap().pressed,
            vec!["0/tool/create/btn", "0/dlg/next", "0/dlg/confirm"]
        );
    }

    /// Runs `game_scouting_focus_manage` `create` on a window that shows only `button` as the
    /// Create Focus wrapper and returns the paths pressed.
    fn create_focus_with(button: &'static str) -> Vec<String> {
        use std::sync::{Arc, Mutex};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake;

        #[derive(Default)]
        struct State {
            pressed: Vec<String>,
            dialog: bool,
            step_two: bool,
        }
        let state = Arc::new(Mutex::new(State::default()));
        let st = state.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut st = st.lock().unwrap();
            let mut elements = vec![
                fake::element("0/tool", Some(FOCUS_TOOL), "View", None, &[]),
                fake::element("0/tool/create", Some(button), "View", None, &[FOCUS_TOOL]),
                fake::element("0/tool/create/btn", None, "SIButton", None, &[button]),
            ];
            if st.dialog {
                elements.push(fake::element(
                    "0/dlg",
                    Some(FOCUS_DIALOG),
                    "View",
                    None,
                    &[],
                ));
                elements.push(fake::element(
                    "0/dlg/next",
                    None,
                    "SIButton",
                    None,
                    &["NextButton"],
                ));
                if st.step_two {
                    elements.push(fake::element(
                        "0/dlg/confirm",
                        None,
                        "SIButton",
                        None,
                        &["ConfirmButtonVisible"],
                    ));
                }
            }
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec![RECRUITMENT_SCREEN, FOCUS_TOOL];
                    if st.dialog {
                        panels.push(FOCUS_DIALOG);
                    }
                    json!({ "open_panels": panels })
                }
                "ui_find" => fake::find(&elements, &req),
                "ui_press" => {
                    let path = req["path"].as_str().unwrap().to_string();
                    match path.as_str() {
                        "0/tool/create/btn" => st.dialog = true,
                        "0/dlg/next" => st.step_two = true,
                        "0/dlg/confirm" => st.dialog = false,
                        _ => {}
                    }
                    st.pressed.push(path);
                    json!({ "via": "SIButton.Submit" })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = scouting_focus_manage(&json!({ "action": "create", "apply": true }))
            .unwrap_or_else(|err| panic!("{button}: {err:?}"));
        assert_eq!(reply["action"], json!("create"));
        state.lock().unwrap().pressed.clone()
    }

    #[test]
    fn focus_create_confirms_modal_button_and_fails_closed_when_stuck_or_uncounted() {
        use std::sync::{Arc, Mutex};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake;
        use crate::reply::Code;

        #[derive(Clone, Copy)]
        enum Mode {
            ConfirmsAndAdds,
            StuckModal,
            NoRowAdded,
        }

        for mode in [Mode::ConfirmsAndAdds, Mode::StuckModal, Mode::NoRowAdded] {
            #[derive(Default)]
            struct State {
                dialog: bool,
                step_two: bool,
                modal: bool,
                added: bool,
                pressed: Vec<String>,
            }
            let state = Arc::new(Mutex::new(State::default()));
            let st = state.clone();
            let server = ScriptedServer::start(move |line| {
                let req: Value = serde_json::from_str(line).unwrap();
                let mut st = st.lock().unwrap();
                let mut elements = vec![
                    fake::element("0/tool", Some(FOCUS_TOOL), "View", None, &[]),
                    fake::element(
                        "0/tool/create",
                        Some("create-focus-max-res-button"),
                        "View",
                        None,
                        &[FOCUS_TOOL],
                    ),
                    fake::element(
                        "0/tool/create/btn",
                        None,
                        "SIButton",
                        None,
                        &["create-focus-max-res-button"],
                    ),
                    fake::element(
                        "0/tool/r0/n",
                        Some("text"),
                        "SIText",
                        Some("Premier League"),
                        &[FOCUS_TOOL],
                    ),
                    fake::element(
                        "0/tool/r0/c",
                        None,
                        "SIText",
                        Some("10 resultados"),
                        &[FOCUS_TOOL],
                    ),
                ];
                if st.added {
                    elements.push(fake::element(
                        "0/tool/r1/n",
                        Some("text"),
                        "SIText",
                        Some("Audit Focus"),
                        &[FOCUS_TOOL],
                    ));
                    elements.push(fake::element(
                        "0/tool/r1/c",
                        None,
                        "SIText",
                        Some("0 resultados"),
                        &[FOCUS_TOOL],
                    ));
                }
                if st.dialog {
                    elements.push(fake::element(
                        "0/dlg",
                        Some(FOCUS_DIALOG),
                        "View",
                        None,
                        &[],
                    ));
                    elements.push(fake::element(
                        "0/dlg/next",
                        None,
                        "SIButton",
                        None,
                        &["NextButton"],
                    ));
                    if st.step_two {
                        elements.push(fake::element(
                            "0/dlg/confirm",
                            None,
                            "SIButton",
                            None,
                            &["ConfirmButtonVisible"],
                        ));
                    }
                }
                if st.modal {
                    elements.push(fake::element(
                        "0/modal",
                        Some("GenericModalDialog"),
                        "View",
                        None,
                        &[],
                    ));
                    elements.push(fake::element(
                        "0/modal/title",
                        Some("dialog-title"),
                        "SIText",
                        Some("Are you sure you want to confirm this Focus?"),
                        &["GenericModalDialog"],
                    ));
                    elements.push(fake::element(
                        "0/modal/ok_btn",
                        Some("buttons-button-primary-default"),
                        "SIButton",
                        None,
                        &["si-visible-primary", "GenericModalDialog"],
                    ));
                    elements.push(fake::element(
                        "0/modal/ok_btn/txt",
                        Some("text"),
                        "SIText",
                        Some("Confirm"),
                        &[
                            "buttons-button-primary-default",
                            "si-visible-primary",
                            "GenericModalDialog",
                        ],
                    ));
                }
                let result = match req["op"].as_str().unwrap() {
                    "game_state" => {
                        let mut panels = vec![RECRUITMENT_SCREEN, FOCUS_TOOL];
                        if st.dialog {
                            panels.push(FOCUS_DIALOG);
                        }
                        if st.modal {
                            panels.push("GenericModalDialog");
                        }
                        json!({ "open_panels": panels })
                    }
                    "ui_find" => fake::find(&elements, &req),
                    "ui_press" => {
                        let path = req["path"].as_str().unwrap().to_string();
                        match path.as_str() {
                            "0/tool/create/btn" => st.dialog = true,
                            "0/dlg/next" => st.step_two = true,
                            "0/dlg/confirm" => st.modal = true,
                            "0/modal/ok_btn" => match mode {
                                Mode::ConfirmsAndAdds => {
                                    st.modal = false;
                                    st.dialog = false;
                                    st.added = true;
                                }
                                Mode::StuckModal => {}
                                Mode::NoRowAdded => {
                                    st.modal = false;
                                    st.dialog = false;
                                }
                            },
                            _ => {}
                        }
                        st.pressed.push(path);
                        json!({ "via": "SIButton.Submit" })
                    }
                    "translations" => json!({ "strings": {} }),
                    other => panic!("unexpected op {other}"),
                };
                json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let res = scouting_focus_manage(&json!({ "action": "create", "apply": true }));
            match mode {
                Mode::ConfirmsAndAdds => {
                    let reply = res.expect("modal confirm + new focus succeeds (#425)");
                    assert_eq!(reply["confirmed"], json!(true));
                    assert_eq!(reply["dialog_confirmed"], json!(true));
                    assert_eq!(reply["count_before"], json!(1));
                    assert_eq!(reply["count_after"], json!(2));
                    assert!(
                        state
                            .lock()
                            .unwrap()
                            .pressed
                            .contains(&"0/modal/ok_btn".to_string())
                    );
                }
                Mode::StuckModal | Mode::NoRowAdded => {
                    let err =
                        res.expect_err("stuck modal or unchanged count must fail closed (#425)");
                    assert_eq!(err.code, Code::NotConfirmed);
                }
            }
        }
    }

    #[test]
    fn focus_create_finds_the_create_button_at_every_window_width() {
        // 1920×1080 fullscreen shows `create-focus-max-res-button` (#179, live 2026-12-09).
        for button in [
            "create-focus-max-res-button",
            "create-focus-button",
            "create-focus-small-res-button",
        ] {
            assert_eq!(
                create_focus_with(button),
                vec!["0/tool/create/btn", "0/dlg/next", "0/dlg/confirm"],
                "{button}"
            );
        }
    }
}
