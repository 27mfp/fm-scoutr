//! International call-ups (`SquadInternationalsTool`, SquadScreen -> Equipa Principal ->
//! Internacionais), composed in Rust on the UI bridge primitives (ADR 0011).
//!
//! The "Próximos jogos" tab (`UpcomingFixtures`) groups called-up players into one table per
//! competition (UEFA Nations League, a friendly, an under-21 qualifier, ...). The tables are the
//! items of a virtualised list (`HasFixtures` -> `SIScrollView`): only the items near the view
//! exist, and an item's elements are reused for another competition as the list scrolls. A read
//! therefore walks the list from top to bottom and keys what it collects by competition and
//! player, never by path.
//!
//! Every control is located by structure (ADR 0012), not by the words it shows:
//!
//! - a table row is a `BindingRoot` with the `streamed-table__row` class; its cells are its
//!   children in column order (0 the selection radio, `ExpandedToggle`; 1 the player; 2 the
//!   nation; 3 the national squad; 4-7 caps, goals, youth caps, youth goals; 8 the average rating,
//!   a widget that draws no text until there is a rating; 9 the player's expectations; 10 the
//!   international happiness; 11 the instructions);
//! - a competition's title is the first text of its list item outside the rows and the
//!   `column-headers`;
//! - selecting a row whose call-up takes instructions (a friendly, a youth call-up) shows the
//!   screen's actions dropdown (`DropdownMode` under `HasFixtures`); selecting one that does not
//!   (a competitive senior fixture, where the cell reads "N/D") hides it;
//! - that dropdown opens a `FloatingElement` whose entry with a `ChildDropdown` holds the
//!   international instructions; hovering it opens the options as the menu's next child. The
//!   option in force is ticked (`TickedVisible`) and disabled.
//!
//! Choosing an option sends `EventFmxSpeakToDropdownActionComplete` and opens no dialog (live,
//! 2026-12-09). The write is confirmed by reading the option the menu then marks as in force.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::club::{
    dropdown_rows_under, open_squad_first_team_entry, wait_for_modal_and_handle,
};
use crate::game::labels::norm;
use crate::game::ui::{
    Element, LIST_VIEWS, MENU_TRIES, READ_BACK_TRIES, find, not_confirmed, parent, pause, plain,
    poll_for, press, shown,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const TOOL: &str = "SquadInternationalsTool";
/// Label keys for the "Internacionais" entry of the Equipa Principal dropdown (ADR 0013).
const ENTRY_LABELS: [&str; 2] = ["Internacionais", "Internationals"];
const UPCOMING: &str = "UpcomingFixtures";
const HAS_FIXTURES: &str = "HasFixtures";
const TAB_BUTTONS: &str = "TabButtons";
const ACTIONS_MODE: &str = "DropdownMode";
const ROW_CLASS: &str = "streamed-table__row";
const SELECTED_CLASS: &str = "virtualised-list__item--selected";
const ROW_TOGGLE: &str = "ExpandedToggle";
const SELECTION_CELL: &str = "SelectionCell";
const HEADERS: &str = "column-headers";
const MENU: &str = "FloatingElement";
const TICKED: &str = "TickedVisible";
const TOOLTIP_LABEL: &str = "TooltipLabel";

/// How far one scroll step moves the competitions list: well under one view (about 800 px), so
/// a table between two views is read whole in one of them.
const STEP: f64 = 400.0;

/// The cells of a row, by child index, and the key each is reported under.
const COLUMNS: [(usize, &str); 11] = [
    (1, "player"),
    (2, "nation"),
    (3, "squad"),
    (4, "caps"),
    (5, "goals"),
    (6, "youth_caps"),
    (7, "youth_goals"),
    (8, "avg_rating"),
    (9, "expectations"),
    (10, "happiness"),
    (11, "instructions"),
];
const NAME_COLUMN: usize = 1;
const INSTRUCTIONS_COLUMN: usize = 11;

/// One table row as the current view shows it.
#[derive(Clone, Debug)]
struct Row {
    path: String,
    competition: String,
    selected: bool,
    cells: BTreeMap<usize, String>,
}

impl Row {
    fn name(&self) -> &str {
        self.cells.get(&NAME_COLUMN).map_or("", String::as_str)
    }

    fn instructions(&self) -> Option<&str> {
        self.cells.get(&INSTRUCTIONS_COLUMN).map(String::as_str)
    }

    fn to_json(&self) -> Value {
        let mut out = serde_json::Map::new();
        for (col, key) in COLUMNS {
            out.insert(key.into(), json!(self.cells.get(&col)));
        }
        out.insert("competition".into(), json!(self.competition));
        Value::Object(out)
    }
}

/// One view of the competitions list: the rows it holds and, per competition, its column headers.
#[derive(Default)]
struct View {
    rows: Vec<Row>,
    headers: Vec<(String, Vec<String>)>,
}

/// The upcoming-fixtures list of an open `SquadInternationalsTool`, after switching to the
/// "Próximos jogos" tab when the other one is showing. `None` when nobody is called up.
fn fixtures_list(root: &str) -> Result<Option<(String, String)>, ToolError> {
    let locate = || -> Result<Option<(String, String)>, ToolError> {
        let Some(has) = find(json!({ "name": HAS_FIXTURES, "under": root, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.under(UPCOMING))
        else {
            return Ok(None);
        };
        let list = find(json!({ "type": "SIScrollView", "under": has.path, "limit": 5 }))?
            .into_iter()
            .filter(|el| el.shown)
            .min_by_key(|el| el.path.matches('/').count());
        Ok(list.map(|list| (has.path, list.path)))
    };
    if let Some(found) = locate()? {
        return Ok(Some(found));
    }
    // The "Jogos anteriores" tab may be showing: press "Próximos jogos", the segment under
    // `TabButtons` -> `UpcomingFixtures`.
    let tab = shown(json!({ "type": "SIButton", "under": root, "limit": 20 }))?
        .into_iter()
        .find(|el| el.under(TAB_BUTTONS) && el.under(UPCOMING));
    let Some(tab) = tab else {
        return Ok(None);
    };
    press(&tab)?;
    poll_for(MENU_TRIES, locate)
}

/// Read the rows and tables the list holds in its current view.
fn read_view(list: &str) -> Result<View, ToolError> {
    let cells = find(json!({ "type": SELECTION_CELL, "under": list }))?;
    let mut rows: Vec<Row> = Vec::new();
    let mut titles: HashMap<String, String> = HashMap::new();
    let mut classes: HashMap<String, HashMap<String, Vec<String>>> = HashMap::new();
    let mut view = View::default();
    for cell in cells {
        if !cell.shown {
            continue;
        }
        let row_path = parent(&cell.path).to_string();
        let Some(item) = list_item(list, &row_path) else {
            continue;
        };
        let container = parent(&row_path).to_string();
        if !titles.contains_key(&item) {
            let (title, headers) = read_item_heading(&item, &container)?;
            if let Some(title) = &title {
                view.headers.push((title.clone(), headers));
            }
            titles.insert(item.clone(), title.unwrap_or_default());
        }
        if !classes.contains_key(&container) {
            classes.insert(container.clone(), row_classes_under(&container)?);
        }
        // A table with many nested binding roots can fill the container query's limit before
        // its later rows: ask such a row for its own classes.
        let row_classes = match classes[&container].get(&row_path) {
            Some(found) => Some(found.clone()),
            None => row_classes(&row_path)?,
        };
        let texts = find(json!({ "type": "SIText", "under": row_path, "limit": 60 }))?;
        if row_classes
            .as_ref()
            .is_some_and(|c| !c.iter().any(|c| c == ROW_CLASS))
        {
            continue;
        }
        let mut by_col: BTreeMap<usize, String> = BTreeMap::new();
        for text in texts {
            if !text.shown || text.name.as_deref() == Some(TOOLTIP_LABEL) {
                continue;
            }
            let Some(col) = column_of(&row_path, &text.path) else {
                continue;
            };
            if let Some(value) = plain(&text) {
                by_col.entry(col).or_insert(value);
            }
        }
        if by_col.get(&NAME_COLUMN).is_none_or(String::is_empty) {
            continue;
        }
        rows.push(Row {
            path: row_path,
            competition: titles.get(&item).cloned().unwrap_or_default(),
            selected: row_classes.is_some_and(|c| c.iter().any(|c| c == SELECTED_CLASS)),
            cells: by_col,
        });
    }
    view.rows = rows;
    Ok(view)
}

/// Read the current view once every row it holds shows its table's title. A recycled item
/// rebinds a frame or two after a scroll, its title still empty, so re-read it a few times.
fn read_settled_view(list: &str) -> Result<View, ToolError> {
    let mut view = read_view(list)?;
    for _ in 0..MENU_TRIES {
        if view.rows.iter().all(|r| !r.competition.is_empty()) {
            break;
        }
        pause();
        view = read_view(list)?;
    }
    Ok(view)
}

/// The list item (one competition's table) a row path sits in: the list's view holds one child
/// per item, `list/<view>/<item>`.
fn list_item(list: &str, row: &str) -> Option<String> {
    let rest = row.strip_prefix(list)?.strip_prefix('/')?;
    let mut segments = rest.split('/');
    let view = segments.next()?;
    let item = segments.next()?;
    Some(format!("{list}/{view}/{item}"))
}

/// The child index of the row's cell that holds `path`.
fn column_of(row: &str, path: &str) -> Option<usize> {
    path.strip_prefix(row)?
        .strip_prefix('/')?
        .split('/')
        .next()?
        .parse()
        .ok()
}

/// A competition item's title and the labels of its column headers, as shown: the item's texts
/// outside its rows (`rows`, the rows' container) and outside any tooltip. A title not drawn yet
/// (a recycled item still rebinding) reads as `None`, never as another text.
fn read_item_heading(item: &str, rows: &str) -> Result<(Option<String>, Vec<String>), ToolError> {
    let texts = shown(json!({ "type": "SIText", "under": item, "limit": 60 }))?;
    let inside_rows = format!("{rows}/");
    let mut title = None;
    let mut headers = Vec::new();
    for text in texts {
        if text.path.starts_with(&inside_rows) || text.name.as_deref() == Some(TOOLTIP_LABEL) {
            continue;
        }
        if text.under(HEADERS) {
            if let Some(label) = plain(&text) {
                headers.push(label);
            }
            continue;
        }
        if title.is_none() {
            if let Some(found) = plain(&text) {
                title = Some(found);
            } else {
                // The first heading text is the title; empty means it has not been drawn yet.
                break;
            }
        }
    }
    Ok((title, headers))
}

/// The classes of the `BindingRoot`s directly under `container`: a table's rows.
fn row_classes_under(container: &str) -> Result<HashMap<String, Vec<String>>, ToolError> {
    let depth = container.matches('/').count() + 1;
    Ok(
        find(json!({ "type": "BindingRoot", "under": container, "limit": 200 }))?
            .into_iter()
            .filter(|el| el.path.matches('/').count() == depth)
            .map(|el| (el.path, el.classes))
            .collect(),
    )
}

/// The classes of the `BindingRoot` at `row` itself. `ui_find` visits `under` first, so a limit of
/// one reaches the row however many binding roots its table holds.
fn row_classes(row: &str) -> Result<Option<Vec<String>>, ToolError> {
    Ok(
        find(json!({ "type": "BindingRoot", "under": row, "limit": 1 }))?
            .into_iter()
            .find(|el| el.path == row)
            .map(|el| el.classes),
    )
}

/// Whether `row` shows as selected.
fn row_selected(row: &str) -> Result<bool, ToolError> {
    Ok(row_classes(row)?.is_some_and(|c| c.iter().any(|c| c == SELECTED_CLASS)))
}

/// Walk the whole list from the top, calling `visit` on each view until it returns a value.
/// Returns that value (with the list left where it was found) and whether the walk reached the
/// list's end.
fn walk<T>(
    list: &str,
    mut visit: impl FnMut(View) -> Result<Option<T>, ToolError>,
) -> Result<(Option<T>, bool), ToolError> {
    let mut max = bridge::ui_set_value(list, json!(0))?["max"]
        .as_f64()
        .unwrap_or(0.0);
    let mut offset = 0.0;
    for _ in 0..LIST_VIEWS {
        pause();
        if let Some(found) = visit(read_settled_view(list)?)? {
            return Ok((Some(found), true));
        }
        if offset >= max {
            return Ok((None, true));
        }
        offset = (offset + STEP).min(max);
        // The scroll range grows as taller tables are drawn: follow the latest one.
        if let Some(m) = bridge::ui_set_value(list, json!(offset))?["max"].as_f64() {
            max = m;
        }
    }
    Ok((None, false))
}

/// The `game_internationals_read` tool: open `SquadInternationalsTool` and read every called-up
/// player of every competition table on "Próximos jogos", scrolling the virtualised list.
pub fn internationals_read(_arguments: &Value) -> ToolResult {
    let root = open_squad_first_team_entry(&ENTRY_LABELS, TOOL)?;
    let Some((_, list)) = fixtures_list(&root)? else {
        return Ok(json!({
            "count": 0,
            "competitions": [],
            "players": [],
            "complete": true,
        }));
    };
    close_menu(&root)?;

    let mut players: Vec<Row> = Vec::new();
    let mut order: Vec<String> = Vec::new();
    let mut columns: HashMap<String, Vec<String>> = HashMap::new();
    let (_, complete) = walk(&list, |view| {
        for (title, headers) in view.headers {
            if !order.contains(&title) {
                order.push(title.clone());
            }
            if !headers.is_empty() {
                columns.entry(title).or_insert(headers);
            }
        }
        for row in view.rows {
            if !players
                .iter()
                .any(|p| p.competition == row.competition && p.name() == row.name())
            {
                players.push(row);
            }
        }
        Ok(None::<()>)
    })?;
    let _ = bridge::ui_set_value(&list, json!(0));
    // A row read before its table's title settled is kept only when no titled read covered it.
    let titled: Vec<String> = players
        .iter()
        .filter(|p| !p.competition.is_empty())
        .map(|p| p.name().to_string())
        .collect();
    players.retain(|p| !p.competition.is_empty() || !titled.iter().any(|n| n == p.name()));

    // List the players table by table, in the order the screen shows the tables.
    players.sort_by_key(|p| {
        order
            .iter()
            .position(|t| *t == p.competition)
            .unwrap_or(usize::MAX)
    });
    let competitions: Vec<Value> = order
        .iter()
        .map(|title| {
            json!({
                "competition": title,
                "count": players.iter().filter(|p| &p.competition == title).count(),
                "columns": columns.get(title),
            })
        })
        .collect();
    Ok(json!({
        "count": players.len(),
        "competitions": competitions,
        "players": players.iter().map(Row::to_json).collect::<Vec<_>>(),
        "complete": complete,
    }))
}

/// Find `player`'s row, scrolling the list, and leave it in view. Exact names (ignoring case and
/// accents' composition) win; otherwise a single row whose name contains `player`.
fn locate_row(list: &str, player: &str) -> Result<Row, ToolError> {
    let want = norm(player);
    let mut partial: Vec<(String, String)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let (exact, _) = walk(list, |view| {
        for row in view.rows {
            let name = norm(row.name());
            if name == want {
                return Ok(Some(row));
            }
            if !seen.contains(&format!("{}|{}", row.competition, row.name())) {
                seen.push(format!("{}|{}", row.competition, row.name()));
                if name.contains(&want) {
                    partial.push((row.name().to_string(), row.competition.clone()));
                }
            }
        }
        Ok(None)
    })?;
    if let Some(row) = exact {
        return Ok(row);
    }
    match partial.as_slice() {
        [] => Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{player:?} is not among the players called up for upcoming internationals"),
            "Call game_internationals_read for the called-up players and pass one of their names.",
        )),
        [(only, _)] => {
            let only = norm(only);
            let (row, _) = walk(list, |view| {
                Ok(view.rows.into_iter().find(|row| norm(row.name()) == only))
            })?;
            row.ok_or_else(|| {
                not_confirmed(TOOL, format!("{player:?} could not be scrolled into view"))
            })
        }
        many => Err(ToolError::invalid(
            format!("{player:?} matches several called-up players"),
            "Pass the full name as game_internationals_read lists it.",
        )
        .with_details(json!({
            "candidates": many
                .iter()
                .map(|(name, competition)| json!({ "player": name, "competition": competition }))
                .collect::<Vec<_>>(),
        }))),
    }
}

/// The screen's actions dropdown, when it is showing.
fn actions_dropdown(root: &str) -> Result<Option<Element>, ToolError> {
    let Some(mode) = find(json!({ "name": ACTIONS_MODE, "under": root, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown && el.under(HAS_FIXTURES))
    else {
        return Ok(None);
    };
    Ok(
        shown(json!({ "type": "SIDropdown", "under": mode.path, "limit": 3 }))?
            .into_iter()
            .next(),
    )
}

/// The open actions menu: a shown `FloatingElement` with dropdown rows (a tooltip is a
/// `FloatingElement` too, without rows).
fn open_menu() -> Result<Option<Element>, ToolError> {
    for menu in find(json!({ "name": MENU, "limit": 5 }))? {
        if !menu.shown || menu.children == 0 {
            continue;
        }
        if !find(json!({ "type": "DropdownRow", "under": menu.path, "limit": 1 }))?.is_empty() {
            return Ok(Some(menu));
        }
    }
    Ok(None)
}

/// Close the actions menu if it is open, by pressing the dropdown that opened it.
fn close_menu(root: &str) -> Result<(), ToolError> {
    if open_menu()?.is_none() {
        return Ok(());
    }
    if let Some(dropdown) = actions_dropdown(root)? {
        press(&dropdown)?;
        let _ = poll_for(MENU_TRIES, || Ok(open_menu()?.is_none().then_some(())))?;
    }
    Ok(())
}

/// Select `row` with its radio and wait for the selection to show.
fn select_row(row: &Row) -> Result<(), ToolError> {
    if row.selected {
        return Ok(());
    }
    let toggle = find(json!({ "name": ROW_TOGGLE, "under": row.path, "limit": 3 }))?
        .into_iter()
        .next();
    match toggle {
        Some(toggle) => press(&toggle)?,
        None => bridge::ui_press(&format!("{}/0", row.path), None, false)?,
    };
    let selected = poll_for(MENU_TRIES, || Ok(row_selected(&row.path)?.then_some(())))?;
    if selected.is_none() {
        return Err(not_confirmed(
            TOOL,
            format!("{}'s row did not show as selected", row.name()),
        ));
    }
    Ok(())
}

/// The options of the open submenu, each with whether it is the one in force: ticked
/// (`TickedVisible`) or, on a layout without the tick, the only disabled one.
fn read_choices(submenu: &str) -> Result<Vec<Choice>, ToolError> {
    let mut choices = Vec::new();
    for row in find(json!({ "type": "DropdownRow", "under": submenu, "limit": 30 }))? {
        if !row.shown {
            continue;
        }
        let texts = shown(json!({ "type": "SIText", "under": row.path, "limit": 10 }))?;
        let Some(mut element) = texts
            .into_iter()
            .find(|t| t.name.as_deref() != Some(TOOLTIP_LABEL) && plain(t).is_some())
        else {
            continue;
        };
        let label = plain(&element).unwrap_or_default();
        element.enabled &= row.enabled;
        let current = find(json!({ "name": TICKED, "under": row.path, "limit": 2 }))?
            .iter()
            .any(|el| el.shown);
        choices.push(Choice {
            label,
            element,
            current,
        });
    }
    if !choices.iter().any(|c| c.current) {
        let disabled: Vec<usize> = (0..choices.len())
            .filter(|&i| !choices[i].element.enabled)
            .collect();
        if let [only] = disabled.as_slice() {
            choices[*only].current = true;
        }
    }
    Ok(choices)
}

/// One international instruction option of the open submenu.
struct Choice {
    label: String,
    element: Element,
    current: bool,
}

/// The instructions entry and its options for the selected row. `None` when the screen offers no
/// actions for it (the actions dropdown stays hidden, or no entry opens options).
fn open_options(root: &str) -> Result<Option<(String, Vec<Choice>)>, ToolError> {
    // The dropdown follows the selection one frame late: give it a moment either way.
    let Some(dropdown) = poll_for(3, || actions_dropdown(root))? else {
        return Ok(None);
    };
    if open_menu()?.is_none() {
        press(&dropdown)?;
    }
    let Some(menu) = poll_for(MENU_TRIES, open_menu)? else {
        return Err(not_confirmed(TOOL, "the actions menu did not open"));
    };
    let entries = dropdown_rows_under(&format!("{}/0", menu.path))?;
    let Some((entry, _, Some(child))) = entries
        .into_iter()
        .find(|(_, _, child)| child.as_ref().is_some_and(|c| c.enabled))
    else {
        close_menu(root)?;
        return Ok(None);
    };
    match bridge::ui_hover(&child.path, None) {
        Ok(_) => {}
        Err(err) if err.code == Code::BackendError && err.message.contains("unknown op") => {
            press(&child)?;
        }
        Err(err) => return Err(err),
    }
    let Some(submenu) = poll_for(MENU_TRIES, || {
        Ok(open_menu()?
            .filter(|m| m.children >= 2)
            .map(|m| format!("{}/{}", m.path, m.children - 1)))
    })?
    else {
        close_menu(root)?;
        return Err(not_confirmed(
            TOOL,
            format!("the {entry:?} options did not open"),
        ));
    };
    // The options' labels bind a frame or two after the submenu attaches.
    let Some(choices) = poll_for(MENU_TRIES, || {
        let choices = read_choices(&submenu)?;
        Ok((!choices.is_empty()).then_some(choices))
    })?
    else {
        close_menu(root)?;
        return Err(not_confirmed(
            TOOL,
            format!("the {entry:?} options opened without any option"),
        ));
    };
    Ok(Some((entry, choices)))
}

fn resolve_choice(choices: &[Choice], wanted: &Value) -> Option<usize> {
    if let Some(index) = wanted.as_u64() {
        let index = index as usize;
        return (index < choices.len()).then_some(index);
    }
    let raw = wanted.as_str()?.trim();
    let want = norm(raw);
    if want.is_empty() {
        return None;
    }
    if let Some(exact) = choices.iter().position(|c| norm(&c.label) == want) {
        return Some(exact);
    }
    let partial: Vec<usize> = choices
        .iter()
        .enumerate()
        .filter(|(_, c)| norm(&c.label).contains(&want))
        .map(|(i, _)| i)
        .collect();
    match partial.as_slice() {
        [only] => Some(*only),
        _ => raw.parse::<usize>().ok().filter(|&i| i < choices.len()),
    }
}

fn options_json(choices: &[Choice]) -> Vec<Value> {
    choices
        .iter()
        .enumerate()
        .map(|(index, c)| {
            json!({
                "index": index,
                "label": c.label,
                "enabled": c.element.enabled,
                "current": c.current,
            })
        })
        .collect()
}

fn current_label(choices: &[Choice]) -> Option<String> {
    choices.iter().find(|c| c.current).map(|c| c.label.clone())
}

/// The `game_internationals_manage` tool: on `SquadInternationalsTool`, find `player`'s row among
/// the competition tables, select it and open the screen's actions menu. Without `instruction`,
/// or with `confirm: false`, list the international instruction options and close the menu;
/// with both, choose the option and confirm it by reading back the option in force and the
/// row's instructions cell.
pub fn internationals_manage(arguments: &Value) -> ToolResult {
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player is required",
                "Pass the called-up player's name as game_internationals_read lists it.",
            )
        })?;
    let wanted = match arguments.get("instruction") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) if n.as_u64().is_some() => Some(Value::Number(n.clone())),
        Some(Value::String(s)) if !s.trim().is_empty() => Some(Value::String(s.trim().into())),
        Some(_) => {
            return Err(ToolError::invalid(
                "instruction must be a non-empty label or a 0-based option index",
                "Omit instruction to list the player's international instruction options.",
            ));
        }
    };
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let root = open_squad_first_team_entry(&ENTRY_LABELS, TOOL)?;
    let Some((_, list)) = fixtures_list(&root)? else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "no player is called up for upcoming internationals",
            "International instructions can be set only while a player has an upcoming call-up.",
        ));
    };
    close_menu(&root)?;
    let row = locate_row(&list, player)?;
    let name = row.name().to_string();
    let competition = row.competition.clone();
    let before = row.instructions().map(str::to_string);
    select_row(&row)?;

    let Some((entry, choices)) = open_options(&root)? else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "{name} ({competition}) takes no international instructions: the game offers no \
                 actions for this call-up (instructions: {})",
                before.as_deref().unwrap_or("-")
            ),
            "The game decides which call-ups take instructions (a friendly does; a competitive \
             fixture usually shows N/D): choose a player whose instructions read \"---\" or \
             an instruction in game_internationals_read.",
        )
        .with_details(json!({
            "player": name,
            "competition": competition,
            "instructions": before,
        })));
    };
    let labels: Vec<String> = choices.iter().map(|c| c.label.clone()).collect();
    let chosen = match &wanted {
        Some(w) => match resolve_choice(&choices, w) {
            Some(index) => Some(index),
            None => {
                close_menu(&root)?;
                return Err(ToolError::invalid(
                    format!("no international instruction matches {w}"),
                    format!("Pass one of: {}", labels.join(", ")),
                )
                .with_details(json!({ "options": labels })));
            }
        },
        None => None,
    };

    if chosen.is_none() || !confirm {
        let current = current_label(&choices);
        let options = options_json(&choices);
        close_menu(&root)?;
        return Ok(json!({
            "changed": false,
            "confirmed": false,
            "player": name,
            "competition": competition,
            "instructions": before,
            "action_entry": entry,
            "current": current,
            "options": options,
            "selected_preview": chosen.map(|i| labels[i].clone()),
            "note": "Dry run: pass instruction and apply: true to set the international instruction.",
        }));
    }

    let index = chosen.unwrap_or_default();
    let choice = &choices[index];
    if choice.current {
        close_menu(&root)?;
        return Ok(json!({
            "changed": false,
            "confirmed": true,
            "player": name,
            "competition": competition,
            "instruction": choice.label,
            "instructions": before,
            "current": choice.label,
            "note": "That instruction is already in force.",
        }));
    }
    if !choice.element.enabled {
        close_menu(&root)?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the instruction {:?} is disabled for {name}", choice.label),
            "Choose an enabled option from the preview.",
        )
        .with_details(json!({ "options": options_json(&choices) })));
    }
    let label = choice.label.clone();
    press(&choice.element)?;
    let _ = poll_for(MENU_TRIES, || Ok(open_menu()?.is_none().then_some(())))?;
    let (dialog_title, dialog_message, dialog_confirmed) = wait_for_modal_and_handle(true)?;

    // Read back: the row's instructions cell, then the option the menu marks as in force.
    // Each poll replaces the last: a row that left the table (a withdrawal) must not linger.
    let same = |r: &Row| r.competition == competition && r.name() == name;
    let mut after_row = None;
    for _ in 0..READ_BACK_TRIES {
        pause();
        after_row = read_settled_view(&list)?.rows.into_iter().find(same);
        if after_row
            .as_ref()
            .is_some_and(|r| r.instructions() != before.as_deref())
        {
            break;
        }
    }
    // Only when the row is out of view, walk the list for it (same competition and player).
    let after_row = match after_row {
        Some(row) => Some(row),
        None => walk(&list, |view| Ok(view.rows.into_iter().find(same)))?.0,
    };
    let Some(after_row) = after_row else {
        return Ok(json!({
            "changed": true,
            "confirmed": false,
            "player": name,
            "competition": competition,
            "instruction": label,
            "instructions_before": before,
            "row_present": false,
            "dialog_title": dialog_title,
            "dialog_message": dialog_message,
            "dialog_confirmed": dialog_confirmed,
            "note": "The player's row left the call-up table after the instruction; read \
                     game_internationals_read to see the squad now.",
        }));
    };
    let instructions = after_row.instructions().map(str::to_string);
    select_row(&after_row)?;
    let current = match open_options(&root)? {
        Some((_, after)) => {
            let current = current_label(&after);
            close_menu(&root)?;
            current
        }
        None => None,
    };
    if current.as_deref() != Some(label.as_str()) {
        return Err(not_confirmed(
            TOOL,
            format!(
                "chose {label:?} for {name} but the menu shows {:?} in force",
                current.as_deref().unwrap_or("nothing")
            ),
        ));
    }
    Ok(json!({
        "changed": true,
        "confirmed": true,
        "player": name,
        "competition": competition,
        "action_entry": entry,
        "instruction": label,
        "current": current,
        "instructions_before": before,
        "instructions": instructions,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_confirmed": dialog_confirmed,
    }))
}

#[cfg(test)]
#[path = "internationals_tests.rs"]
mod tests;
