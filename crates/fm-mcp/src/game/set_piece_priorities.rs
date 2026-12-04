//! Set-piece priorities: the "Reordenar a sua equipa" popup (`SetPieceInstructionPopupCard`),
//! opened from a category header on the set-piece screen. The squad is ranked once per category
//! (Ameaças Aéreas, Ameaças na Grande Área, Criadores, Recuperadores Defensivos); on match day a
//! category's instructions go to its best-ranked available players, the first instruction to the
//! best. A second list ranks the categories, which decides where a player ranked in several
//! categories goes.
//!
//! Each row is an `FMDraggableObject` named `DragObject`. Rows move by dragging, or by the up and
//! down `SIButton`s inside them (under `upenabled` / `downenabled`), which answer a press.

use serde_json::{Value, json};

use crate::game::recruitment::same_player;
use crate::game::set_piece_routines::press_category_header;
use crate::game::tactics::{open_set_pieces_tool, refuse_delegated_set_pieces, set_pieces_manage};
use crate::game::ui::{
    Element, READ_BACK_TRIES, common_prefix, find, not_confirmed, plain, press, read_until, shown,
    wait_for,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const POPUP: &str = "SetPieceInstructionPopupCard";
const ROW: &str = "DragObject";
const TAB_GROUP: &str = "ButtonGroup-";
const TAB_ACTIVE: &str = "buttongroup__button--active";
const UP: &str = "upenabled";
const DOWN: &str = "downenabled";
const CLOSE: &str = "close-button";
const HEADING: &str = "TIFO-TableHeaderTemplate";
const STEP: &str = "set-piece priorities";

/// One row of either list: a player in the current category's ranking, or a category.
#[derive(Clone, Debug, Default)]
struct Row {
    label: String,
    number: Option<String>,
    status: Option<String>,
    ratings: Vec<String>,
    up: Option<Element>,
    down: Option<Element>,
    fixed: bool,
}

#[derive(Clone, Debug, Default)]
struct Lists {
    category: Option<String>,
    categories: Vec<(String, bool)>,
    columns: Vec<String>,
    players: Vec<Row>,
    order: Vec<Row>,
}

fn popup() -> Result<Option<String>, ToolError> {
    Ok(find(json!({ "name": POPUP, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .map(|el| el.path))
}

fn open_popup() -> Result<String, ToolError> {
    if let Some(root) = popup()? {
        return Ok(root);
    }
    press_category_header()?;
    wait_for(STEP, "the Reordenar a sua equipa popup opening", popup)
}

/// Close the popup by its close button and wait for it to go.
fn close_popup(root: &str) -> Result<bool, ToolError> {
    let Some(button) = shown(json!({ "type": "SIButton", "under": root, "limit": 10 }))?
        .into_iter()
        .find(|el| el.under(CLOSE))
    else {
        return Ok(false);
    };
    press(&button)?;
    Ok(read_until(READ_BACK_TRIES, || Ok(popup()?.is_none()), |gone| *gone)?.0)
}

/// The category tabs: label, button and whether it is the one shown.
fn tabs(root: &str) -> Result<Vec<(String, Element, bool)>, ToolError> {
    let buttons: Vec<Element> = shown(json!({ "type": "SIButton", "under": root, "limit": 200 }))?
        .into_iter()
        .filter(|el| {
            el.ancestors
                .iter()
                .take(2)
                .any(|a| a.starts_with(TAB_GROUP))
        })
        .collect();
    let mut out = Vec::new();
    for button in buttons {
        let label = shown(json!({ "type": "SIText", "under": button.path, "limit": 3 }))?
            .iter()
            .find_map(plain)
            .unwrap_or_default();
        let active = button.classes.iter().any(|c| c == TAB_ACTIVE);
        out.push((label, button, active));
    }
    Ok(out)
}

fn inside(outer: &str, element: &Element) -> bool {
    element.path.starts_with(&format!("{outer}/"))
}

fn read_lists(root: &str) -> Result<Lists, ToolError> {
    let tabs = tabs(root)?;
    let rows = shown(json!({ "name": ROW, "under": root, "limit": 80 }))?;
    let names = shown(json!({ "name": "primary-text", "under": root, "limit": 80 }))?;
    let numbers = shown(json!({ "name": "fm-tactics-shirt-number", "under": root, "limit": 80 }))?;
    let statuses = shown(json!({ "name": "PositionDetails", "under": root, "limit": 80 }))?;
    let badges = shown(json!({ "name": "badge-text", "under": root, "limit": 200 }))?;
    let buttons = shown(json!({ "type": "SIButton", "under": root, "limit": 200 }))?;
    let headings: Vec<Element> = shown(json!({ "name": "text", "under": root, "limit": 40 }))?
        .into_iter()
        .filter(|el| el.under(HEADING))
        .collect();

    let mut players = Vec::new();
    let mut order = Vec::new();
    for row in &rows {
        let button = |kind: &str| {
            buttons
                .iter()
                .find(|b| inside(&row.path, b) && b.under(kind))
                .cloned()
        };
        let (up, down) = (button(UP), button(DOWN));
        if let Some(name) = names.iter().find(|n| inside(&row.path, n)) {
            let pick = |els: &[Element]| els.iter().find(|e| inside(&row.path, e)).and_then(plain);
            players.push(Row {
                label: plain(name).unwrap_or_default(),
                number: pick(&numbers),
                status: pick(&statuses),
                ratings: badges
                    .iter()
                    .filter(|b| inside(&row.path, b))
                    .filter_map(plain)
                    .collect(),
                up,
                down,
                fixed: false,
            });
        } else {
            // A category row: its label is the text right under the row, its rank sits deeper.
            let texts = shown(json!({ "type": "SIText", "under": row.path, "limit": 10 }))?;
            let Some(label) = texts
                .iter()
                .find(|t| t.ancestors.first().is_some_and(|a| a == ROW))
            else {
                continue;
            };
            order.push(Row {
                label: plain(label).unwrap_or_default(),
                fixed: !label.enabled,
                up,
                down,
                ..Row::default()
            });
        }
    }
    // The ranking's headings ("Escolha", "Jogador", then one per rating) share its table; the
    // categories list has a heading of its own.
    let table = common_prefix(
        rows.iter()
            .filter(|r| names.iter().any(|n| inside(&r.path, n)))
            .map(|r| r.path.as_str()),
    );
    let depth = |el: &Element| common_prefix([el.path.as_str(), table.as_str()].into_iter()).len();
    let best = headings.iter().map(depth).max().unwrap_or(0);
    let columns: Vec<String> = headings
        .iter()
        .filter(|h| depth(h) == best)
        .filter_map(plain)
        .skip(2)
        .collect();
    Ok(Lists {
        category: tabs.iter().find(|t| t.2).map(|t| t.0.clone()),
        categories: tabs.into_iter().map(|(l, _, a)| (l, a)).collect(),
        columns,
        players,
        order,
    })
}

fn lists_json(lists: &Lists) -> Value {
    json!({
        "category": lists.category,
        "categories": lists.categories.iter().map(|(l, _)| l).collect::<Vec<_>>(),
        "ranking": lists.players.iter().enumerate().map(|(i, p)| json!({
            "rank": i + 1,
            "player": p.label,
            "number": p.number,
            "status": p.status,
            "ratings": lists.columns.iter().cloned().zip(p.ratings.iter().map(|r| Value::from(r.clone())))
                .collect::<serde_json::Map<String, Value>>(),
        })).collect::<Vec<_>>(),
        "category_order": lists.order.iter().enumerate().map(|(i, c)| json!({
            "rank": i + 1,
            "category": c.label,
            "fixed": c.fixed,
        })).collect::<Vec<_>>(),
    })
}

fn same_category(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Show the tab for `want` and read it back.
fn choose_category(root: &str, want: &str) -> Result<(), ToolError> {
    let tabs = tabs(root)?;
    let Some((label, button, active)) = tabs.iter().find(|t| same_category(&t.0, want)) else {
        return Err(ToolError::invalid(
            format!("{STEP}: no category {want:?}"),
            "Pass category as one of the listed categories.",
        )
        .with_details(json!({ "categories": tabs.iter().map(|t| &t.0).collect::<Vec<_>>() })));
    };
    if *active {
        return Ok(());
    }
    press(button)?;
    let (done, _) = read_until(
        READ_BACK_TRIES,
        || Ok(read_lists(root)?.category),
        |c| c.as_deref().is_some_and(|c| same_category(c, label)),
    )?;
    if !done {
        return Err(not_confirmed(
            STEP,
            format!("pressed the {label:?} tab but the popup did not show it"),
        ));
    }
    Ok(())
}

/// Move `player` one place up or down in the current category's ranking.
fn move_player(root: &str, before: &Lists, player: &str, up: bool, confirm: bool) -> ToolResult {
    let hits: Vec<(usize, &Row)> = before
        .players
        .iter()
        .enumerate()
        .filter(|(_, p)| same_player(&p.label, player))
        .collect();
    let (index, row) = match hits.as_slice() {
        [one] => *one,
        _ => {
            return Err(ToolError::invalid(
                format!(
                    "{STEP}: {} rows match {player:?} in the ranking the popup shows",
                    hits.len()
                ),
                "Pass the player's full name as listed; a player below the rows the popup shows is not reached.",
            )
            .with_details(json!({
                "ranking": before.players.iter().map(|p| &p.label).collect::<Vec<_>>(),
            })));
        }
    };
    let action = if up { "move_up" } else { "move_down" };
    let button = if up { &row.up } else { &row.down };
    let Some(button) = button.as_ref().filter(|b| b.enabled) else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "{} is {} in the {} ranking",
                row.label,
                if up { "already first" } else { "already last" },
                before.category.as_deref().unwrap_or("current"),
            ),
            "Move the player the other way, or another player.",
        ));
    };
    let want = if up { index - 1 } else { index + 1 };
    if !confirm {
        return Ok(json!({
            "changed": false,
            "action": action,
            "player": row.label,
            "rank_before": index + 1,
            "rank_after": want + 1,
            "note": "Nothing was moved: pass confirm: true to move the player.",
        }));
    }
    press(button)?;
    let (done, after) = read_until(
        READ_BACK_TRIES,
        || read_lists(root),
        |l: &Lists| l.players.get(want).is_some_and(|p| p.label == row.label),
    )?;
    if !done {
        return Err(not_confirmed(
            STEP,
            format!(
                "pressed {action} for {} but the ranking did not move the player",
                row.label
            ),
        ));
    }
    Ok(json!({
        "changed": true,
        "action": action,
        "player": row.label,
        "rank_before": index + 1,
        "rank_after": want + 1,
        "after": lists_json(&after),
    }))
}

/// The `game_set_piece_priorities` tool: read a category's ranking of the squad and the order of
/// the categories, and move a player one place up or down. The popup is closed again on every
/// way out.
pub fn set_piece_priorities(arguments: &Value) -> ToolResult {
    if arguments.get("set_piece_type").is_some() || arguments.get("scenario").is_some() {
        let mut switch = serde_json::Map::new();
        for key in ["set_piece_type", "scenario"] {
            if let Some(value) = arguments.get(key) {
                switch.insert(key.into(), value.clone());
            }
        }
        set_pieces_manage(&Value::Object(switch))?;
    }
    let text = |key: &str| {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let action = text("action");
    let player = text("player");
    let up = match action {
        None => None,
        Some("move_up") => Some(true),
        Some("move_down") => Some(false),
        Some(other) => {
            return Err(ToolError::invalid(
                format!("unknown action {other:?}"),
                "Pass action as move_up or move_down.",
            ));
        }
    };
    if up.is_some() && player.is_none() {
        return Err(ToolError::invalid(
            "player is required with action",
            "Pass the player's name as the ranking lists it.",
        ));
    }
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let tool = open_set_pieces_tool()?;
    refuse_delegated_set_pieces(&tool)?;
    let root = open_popup()?;
    let result = (|| {
        if let Some(category) = text("category") {
            choose_category(&root, category)?;
        }
        let before = read_lists(&root)?;
        match (up, player) {
            (Some(up), Some(player)) => move_player(&root, &before, player, up, confirm),
            _ => Ok(json!({ "changed": false, "lists": lists_json(&before) })),
        }
    })();
    let closed = close_popup(&root);
    let mut reply = result?;
    reply["popup_closed"] = json!(closed?);
    Ok(reply)
}
