//! Save the open career under a new name, and load a save by its name, through the game's FM menu
//! ("Gravar Jogo Como", "Carregar Jogo") and its two save browsers. As ADR 0011 sets out, the flow
//! lives here and the bridge only finds and presses.
//!
//! Mapped live on 2026-12-01 in the Houston career:
//! - Save as: the save browser's text field takes the name, and its "Gravar" writes it while an
//!   `ApplicationProgressPanel` shows.
//! - Load with progress unsaved: the menu entry first asks whether to save ("Sim", "Não",
//!   "Cancelar").
//! - The load browser's rows are a `StreamedTable`: pressing a row's `SelectionCell` selects it
//!   (the plugin calls `SetListSelection`), the details pane shows the chosen name, and only then
//!   is "Carregar" enabled.
//! - The load passes through the loading screen and the main menu before the career is open again.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::career::answer_dialog;
use crate::game::ui::{
    Element, LIST_STEP, LIST_VIEWS, READ_BACK_TRIES, find, not_confirmed, open_panels, parent,
    pause, press, read_until, scan_list, scroll_of, shown, strip_markup, wait_for, wait_for_panel,
    wait_tries,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};
use crate::save::saves;

/// The FM menu in the title bar, and the rows of its open list:
/// `[0]` Save Game, `[1]` Save Game As, `[2]` Load Game, ...
const MENU: &str = "FMMenuDropdown";
const MENU_ROW: &str = "FMMenuDropdownRowBody";
const SAVE_ROW_INDEX: usize = 0;
const SAVE_AS_ROW_INDEX: usize = 1;
const LOAD_ROW_INDEX: usize = 2;

const SAVE_BROWSER: &str = "SaveGameBrowser";
const SAVE_BAR: &str = "SaveGameBottomBar";
/// Primary action button in both `SaveGameBottomBar` (Save) and `LoadGameBottomBar` (Load).
const PRIMARY_BAR_BUTTON: &str = "button-primary-leading-icon-label";
/// What shows while the game writes a save.
const PROGRESS: &str = "ApplicationProgressPanel";

const LOAD_BROWSER: &str = "LoadGameBrowser";
const LOAD_BAR: &str = "LoadGameBottomBar";
/// The load browser's table, the cell that selects a row, and the pane that names the selection.
const LOAD_TABLE: &str = "NonPhoneTable";
const SELECTION_CELL: &str = "SelectionCell";
const DETAILS: &str = "FileSummaryDetails";
const CONFIRM_DIALOG: &str = "GenericModalDialog";

/// Characters a Windows file name cannot hold; the game writes the name as the file's stem.
const FORBIDDEN: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
/// Reads while the game writes a save (about a minute; a 80 MB save took a few seconds).
const SAVE_READS: u32 = 150;
/// Reads while a save loads (about two minutes; it took about ten seconds live).
const LOAD_READS: u32 = 300;

/// The `name` argument, checked as a file name.
fn name_arg(arguments: &Value) -> Result<String, ToolError> {
    let name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if name.is_empty() {
        return Err(ToolError::invalid(
            "name is required: the save's file name without .fm, as the game lists it",
            "Pass name, e.g. \"Tiago Ramos - Houston teste\"; save_list shows the saves on this machine.",
        ));
    }
    if let Some(bad) = name
        .chars()
        .find(|c| FORBIDDEN.contains(c) || c.is_control())
    {
        return Err(ToolError::invalid(
            format!("name {name:?} holds {bad:?}, which a file name cannot"),
            "Pass a plain file name without .fm and without \\ / : * ? \" < > |.",
        ));
    }
    let name = name.strip_suffix(".fm").unwrap_or(name).trim_end();
    if name.is_empty() || name.ends_with('.') {
        return Err(ToolError::invalid(
            format!("name {name:?} is not a file name Windows keeps as written"),
            "Pass a name that does not end in a dot.",
        ));
    }
    Ok(name.to_string())
}

/// Refuse unless a career is open: both browsers are opened from its FM menu.
fn require_career(tool: &str) -> Result<(), ToolError> {
    let state = bridge::game_state()?;
    match state["phase"].as_str() {
        Some("in_game") => Ok(()),
        Some("main_menu") if tool == "game_load_save" => Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "no career is open: this tool loads through an open career's FM menu",
            "Call game_load_career to open the most recent save first, then call game_load_save.",
        )),
        phase => Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("no career is open (phase {phase:?})"),
            "Call game_state; the career has to be open (phase in_game).",
        )),
    }
}

/// Whether two save names are the same file: the game writes in a Windows prefix, where case
/// does not tell files apart.
fn same_file(stem: &str, name: &str) -> bool {
    stem.to_lowercase() == name.to_lowercase()
}

/// The saves on disk with the file stem `name`.
fn on_disk(name: &str) -> Vec<String> {
    saves::scan_in(&saves::roots())
        .into_iter()
        .filter(|save| same_file(&save.name, name))
        .map(|save| save.path.display().to_string())
        .collect()
}

fn same_label(element: &Element, label: &str) -> bool {
    element
        .text
        .as_deref()
        .is_some_and(|text| strip_markup(text).trim() == label)
}

/// Pick row `slot` from the open FM menu's `FMMenuDropdownRowBody` items.
fn pick_fm_menu_row(rows: &[Element], slot: usize) -> Option<&Element> {
    if rows.len() > LOAD_ROW_INDEX {
        return rows.get(slot);
    }
    None
}

/// Open the FM menu and press the `SIText` inside its `slot` row (`1` = Save Game As, `2` = Load Game).
fn press_menu_row(slot: usize, name: &str) -> Result<(), ToolError> {
    let menu = shown(json!({ "type": "SIDropdown" }))?
        .into_iter()
        .find(|element| element.under(MENU))
        .ok_or_else(|| not_confirmed("menu", "the FM menu is not on screen"))?;
    press(&menu)?;
    let row = wait_for("menu", &format!("the FM menu showing {name}"), || {
        let rows = shown(json!({ "name": MENU_ROW, "limit": 30 }))?;
        let Some(body) = pick_fm_menu_row(&rows, slot) else {
            return Ok(None);
        };
        Ok(
            shown(json!({ "type": "SIText", "under": body.path, "limit": 5 }))?
                .into_iter()
                .next()
                .or_else(|| Some(body.clone())),
        )
    })?;
    press(&row)?;
    Ok(())
}

/// The open panel's root, by its name.
fn panel_root(panel: &str) -> Result<Option<String>, ToolError> {
    Ok(find(json!({ "name": panel, "type": "Panel" }))?
        .into_iter()
        .next()
        .map(|root| root.path))
}

/// Pick the unique primary `SIButton` (`button-primary-leading-icon-label`) in `bar`.
fn pick_primary_bar_button<'a>(buttons: &'a [Element], bar: &str) -> Option<&'a Element> {
    buttons
        .iter()
        .find(|el| el.name.as_deref() == Some(PRIMARY_BAR_BUTTON) && el.under(bar))
}

/// The primary `SIButton` in the bottom bar `bar` of the browser panel at `root`.
fn bar_primary_button(root: &str, bar: &str) -> Result<Option<Element>, ToolError> {
    let buttons = shown(json!({
        "name": PRIMARY_BAR_BUTTON,
        "type": "SIButton",
        "under": root,
        "limit": 10
    }))?;
    Ok(pick_primary_bar_button(&buttons, bar).cloned())
}

/// Snapshot the modification times of `.fm` saves on disk so `game_save` can verify which active
/// save file the game wrote.
fn save_mtimes() -> std::collections::BTreeMap<String, Option<std::time::SystemTime>> {
    saves::scan_in(&saves::roots())
        .into_iter()
        .map(|save| {
            let mtime = std::fs::metadata(&save.path)
                .and_then(|m| m.modified())
                .ok();
            (save.path.display().to_string(), mtime)
        })
        .collect()
}

/// The `game_save` tool: trigger FM's native Save Game (`FMMenuDropdown` row 0) to write the open
/// career to its active save file, wait for `ApplicationProgressPanel` to finish, and verify disk
/// update when save folders are visible.
pub fn save_game(_arguments: &Value) -> ToolResult {
    require_career("game_save")?;
    let before = save_mtimes();

    press_menu_row(SAVE_ROW_INDEX, "Save Game")?;
    pause();

    // If the career has never been saved under a name, "Save Game" opens SaveGameBrowser instead
    // of writing directly.
    let panels_after_press = open_panels()?;
    if panels_after_press.iter().any(|p| p == SAVE_BROWSER) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the open career has no save name yet; FM opened SaveGameBrowser instead of overwriting a file",
            "Call game_save_as with a new name to write the first save for this career.",
        ));
    }

    wait_tries("save", "the save finishing", SAVE_READS, || {
        let state = bridge::game_state()?;
        let busy = state["is_processing"] == json!(true)
            || state["open_panels"]
                .as_array()
                .is_some_and(|panels| panels.iter().any(|panel| panel == PROGRESS));
        Ok((!busy).then_some(()))
    })?;

    let after = save_mtimes();
    let updated: Vec<String> = after
        .into_iter()
        .filter_map(|(path, mtime)| {
            let changed = match before.get(&path) {
                None => true,
                Some(prev) => prev != &mtime,
            };
            changed.then_some(path)
        })
        .collect();

    Ok(json!({
        "saved": true,
        "method": "fm_menu",
        "updated_paths": updated,
        "next_step": "The active career save has been written. Call save_list or game_advance to continue.",
    }))
}

/// The `game_save_as` tool: write the open career to a new save named `name`.
pub fn save_as(arguments: &Value) -> ToolResult {
    let name = name_arg(arguments)?;
    require_career("game_save_as")?;
    // A name already taken would need the game's overwrite question, which is not mapped; and the
    // save folders hold other careers' files, so a new name is the only one written.
    let existing = on_disk(&name);
    if !existing.is_empty() {
        return Err(ToolError::invalid(
            format!("a save named {name:?} already exists"),
            "Pass a name no save has (save_list); this tool never overwrites a save.",
        )
        .with_details(json!({ "paths": existing })));
    }

    press_menu_row(SAVE_AS_ROW_INDEX, "Save Game As")?;
    wait_for_panel("save as", SAVE_BROWSER)?;
    let root = wait_for("save as", "the save browser binding", || {
        panel_root(SAVE_BROWSER)
    })?;
    let field = wait_for("save as", "the save name field", || {
        Ok(shown(json!({ "type": "TextField", "under": root }))?
            .into_iter()
            .next())
    })?;
    bridge::ui_set_value(&field.path, json!(name))?;
    let (_, typed) = read_until(
        READ_BACK_TRIES,
        || {
            Ok(find(json!({ "type": "TextField", "under": root }))?
                .into_iter()
                .find(|element| element.path == field.path)
                .and_then(|element| element.value))
        },
        |typed| typed.as_deref() == Some(name.as_str()),
    )?;
    if typed.as_deref() != Some(name.as_str()) {
        return Err(not_confirmed(
            "save as",
            format!("the save name field shows {typed:?}, not {name:?}"),
        ));
    }
    let button = bar_primary_button(&root, SAVE_BAR)?
        .ok_or_else(|| not_confirmed("save as", "the save browser shows no primary save button"))?;
    press(&button)?;

    // The browser closes and the progress panel goes once the file is written.
    wait_tries("save as", "the save finishing", SAVE_READS, || {
        let state = bridge::game_state()?;
        let busy = state["is_processing"] == json!(true)
            || state["open_panels"].as_array().is_some_and(|panels| {
                panels
                    .iter()
                    .any(|panel| panel == SAVE_BROWSER || panel == PROGRESS)
            });
        Ok((!busy).then_some(()))
    })?;
    let written = wait_for("save as", "the save file appearing", || {
        let paths = on_disk(&name);
        Ok((!paths.is_empty()).then_some(paths))
    })?;
    Ok(json!({
        "name": name,
        "paths": written,
        "next_step": "The career goes on in the new save: the game's autosaves now write to this name and keep its older copies as (v02) and (v03). Load it again with game_load_save.",
    }))
}

/// The selection cell of the load list row named exactly `name`, if the row is bound.
fn row_cell(table_root: &str, name: &str) -> Result<Option<Element>, ToolError> {
    let names = shown(json!({ "type": "SIText", "under": table_root, "text": name }))?;
    let cells = shown(json!({ "type": SELECTION_CELL, "under": table_root }))?;
    Ok(pick_row(&names, cells, name))
}

/// Of the rows' selection cells, the one whose row holds a name label equal to `name`: the text
/// search matches a part, and "Houston" is part of "Houston teste".
fn pick_row(names: &[Element], cells: Vec<Element>, name: &str) -> Option<Element> {
    let label = names
        .iter()
        .find(|element| element.under(LOAD_TABLE) && same_label(element, name))?;
    cells
        .into_iter()
        .find(|cell| label.path.starts_with(&format!("{}/", parent(&cell.path))))
}

/// Find the row named `name`, scrolling the virtualised list when it is not bound yet.
fn find_row(root: &str, name: &str) -> Result<Option<Element>, ToolError> {
    if let Some(cell) = row_cell(root, name)? {
        return Ok(Some(cell));
    }
    let Some(first) = shown(json!({ "type": SELECTION_CELL, "under": root }))?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    let Some(list) = scroll_of(&first)? else {
        return Ok(None);
    };
    scan_list(&list, LIST_STEP, LIST_VIEWS, || row_cell(root, name))
}

/// The name the load browser's details pane shows for the selected row.
fn selected_name(root: &str) -> Result<Option<String>, ToolError> {
    Ok(shown(json!({ "type": "SIText", "under": root }))?
        .into_iter()
        .find(|element| element.under(DETAILS))
        .and_then(|element| element.text)
        .map(|text| strip_markup(&text).trim().to_string()))
}

/// A load's progress over `game_state` reads. The old career stays `in_game` under the loading
/// screen and for a moment after it closes; the loaded save's `in_game` is the first one after the
/// phase has left it (live 2026-12-01: in_game with the loading screen, in_game, main_menu,
/// in_game).
#[derive(Default)]
struct LoadWatch {
    left: bool,
}

impl LoadWatch {
    fn done(&mut self, phase: Option<&str>) -> bool {
        let in_game = phase == Some("in_game");
        self.left |= !in_game;
        self.left && in_game
    }
}

/// The `game_load_save` tool: load the save named `name` in place of the open career.
pub fn load_save(arguments: &Value) -> ToolResult {
    let name = name_arg(arguments)?;
    require_career("game_load_save")?;
    if on_disk(&name).is_empty() {
        return Err(ToolError::invalid(
            format!("no save on this machine is named {name:?}"),
            "Pass a name save_list shows, without .fm.",
        ));
    }

    press_menu_row(LOAD_ROW_INDEX, "Load Game")?;
    // With progress unsaved the game first asks whether to save it.
    let asked = wait_for("load", "the load browser or the save question", || {
        let panels = open_panels()?;
        if panels.iter().any(|panel| panel == LOAD_BROWSER) {
            return Ok(Some(false));
        }
        Ok(panels
            .iter()
            .any(|panel| panel == CONFIRM_DIALOG)
            .then_some(true))
    })?;
    // "Sim" does not save in place: it opens the save browser on the career's own name, a save
    // over an existing file that is not mapped (live 2026-12-01). So the answer is always "Não",
    // and a caller who wants the progress kept calls game_save first.
    let dialog = if asked {
        Some(answer_dialog(false)?)
    } else {
        None
    };
    wait_for_panel("load", LOAD_BROWSER)?;
    pause();
    let root = wait_for("load", "the load browser binding", || {
        panel_root(LOAD_BROWSER)
    })?;
    let cell = wait_for("load", "the load list binding its rows", || {
        Ok(shown(json!({ "type": SELECTION_CELL, "under": root }))?
            .into_iter()
            .next())
    })
    .and_then(|_| find_row(&root, &name))?;
    let Some(cell) = cell else {
        let known = on_disk(&name);
        return Err(ToolError::invalid(
            format!("the load list shows no save named exactly {name:?}"),
            "The file is on disk but the load list did not bind its row (another folder, or another \
             game version's tab): the load browser is still open; look with game_ui_find.",
        )
        .with_details(json!({ "dialog": dialog, "paths": known })));
    };
    press(&cell)?;
    let shown_name = wait_for("load", "the details pane naming the selection", || {
        Ok(selected_name(&root)?.filter(|shown| shown == &name))
    })
    .map_err(|_| {
        not_confirmed(
            "load",
            format!("the details pane does not name {name:?} after selecting its row"),
        )
    })?;
    let button = wait_for("load", "the primary load button enabling", || {
        Ok(bar_primary_button(&root, LOAD_BAR)?.filter(|button| button.enabled))
    })?;
    press(&button)?;

    let mut watch = LoadWatch::default();
    wait_tries("load", "the save loading", LOAD_READS, || {
        let state = bridge::game_state()?;
        Ok(watch.done(state["phase"].as_str()).then_some(()))
    })?;
    Ok(json!({
        "name": shown_name,
        "dialog": dialog,
        "next_step": "The save is open: the game's autosaves now write to this name. Call game_state or game_advance to go on.",
    }))
}

#[cfg(test)]
mod tests;
