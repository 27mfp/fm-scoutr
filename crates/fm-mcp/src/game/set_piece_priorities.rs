//! Set-piece priorities: the "Reordenar a sua equipa" popup (`SetPieceInstructionPopupCard`),
//! opened from a category header on the set-piece screen. The squad is ranked once per category
//! (attacking: Ameaças Aéreas, Ameaças na Grande Área, Criadores, Recuperadores Defensivos;
//! defending has its own). The game's tooltip says a category's instructions go to its
//! best-ranked available players on match day, the first instruction to the best, and a move
//! swapped two players' instructions in the starting-eleven preview. A second list ranks the
//! categories, which decides where a player ranked in several categories goes.
//!
//! Each row is an `FMDraggableObject` named `DragObject`. Rows move by dragging, or by the up and
//! down `SIButton`s inside them (under `upenabled` / `downenabled`), which answer a press.
//!
//! `action: "drag"` drags one row onto another by synthetic pointer events (`ui_pointer`, ADR
//! 0011), for a player in the ranking or a category in the category order. It is **unproven
//! live**: what a drop does is read back, a list that did not change is `NotConfirmed`, and
//! `docs/progress.md` is not scored for it until a live run proves it.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::club::wait_for_modal_and_handle;
use crate::game::recruitment::same_player;
use crate::game::set_piece_routines::press_category_header;
use crate::game::tactics::{open_set_pieces_tool, refuse_delegated_set_pieces, set_pieces_manage};
use crate::game::ui::{
    Element, LIST_STEP, LIST_VIEWS, MENU_TRIES, READ_BACK_TRIES, common_prefix, find,
    not_confirmed, pause, plain, poll_for, press, read_until, scan_list, shown, wait_for,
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
const COACH_ASSIGN_DROPDOWN: &str = "SIDropdown_AskSetPieceCoachToAssign";
const MENU: &str = "FloatingElement";
const STEP: &str = "set-piece priorities";
/// The most matches the bridge returns for one lookup.
const LOOKUP_LIMIT: usize = 200;

/// One row of either list: a player in the current category's ranking, or a category.
#[derive(Clone, Debug, Default)]
struct Row {
    label: String,
    /// The row's `DragObject`, the element a drag starts on and is dropped on.
    row: Option<Element>,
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
    let Some(button) = shown(json!({ "type": "SIButton", "under": root, "limit": 200 }))?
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
        let label = shown(json!({ "type": "SIText", "under": button.path, "limit": 20 }))?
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

/// Every shown match of `query`, failing rather than reading a list the lookup cut short. A
/// lookup's limit counts hidden elements too; live 2026-12-04 a view scrolled halfway bound 24
/// rows, 61 buttons and 72 rating badges.
fn every(mut query: Value) -> Result<Vec<Element>, ToolError> {
    query["limit"] = json!(LOOKUP_LIMIT);
    let found = find(query.clone())?;
    if found.len() >= LOOKUP_LIMIT {
        return Err(not_confirmed(
            STEP,
            format!("the popup holds more elements than one lookup returns ({query})"),
        ));
    }
    Ok(found.into_iter().filter(|el| el.shown).collect())
}

fn read_lists(root: &str) -> Result<Lists, ToolError> {
    let tabs = tabs(root)?;
    let rows = every(json!({ "name": ROW, "under": root }))?;
    let names = every(json!({ "name": "primary-text", "under": root }))?;
    let numbers = every(json!({ "name": "fm-tactics-shirt-number", "under": root }))?;
    let statuses = every(json!({ "name": "PositionDetails", "under": root }))?;
    let badges = every(json!({ "name": "badge-text", "under": root }))?;
    let buttons = every(json!({ "type": "SIButton", "under": root }))?;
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
                row: Some(row.clone()),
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
            let texts = shown(json!({ "type": "SIText", "under": row.path, "limit": 40 }))?;
            let Some(label) = texts
                .iter()
                .find(|t| t.ancestors.first().is_some_and(|a| a == ROW))
            else {
                continue;
            };
            order.push(Row {
                label: plain(label).unwrap_or_default(),
                row: Some(row.clone()),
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

/// The scroll view the ranking lives in: the deepest one holding a player's name. The ranking is
/// virtualised (live 2026-12-04: 13 of the squad's rows bound at a time, the rest reached by
/// scrolling), so only the rows near its offset exist.
fn ranking_scroll(root: &str) -> Result<Option<String>, ToolError> {
    let names = shown(json!({ "name": "primary-text", "under": root, "limit": 80 }))?;
    Ok(
        shown(json!({ "type": "SIScrollView", "under": root, "limit": 20 }))?
            .into_iter()
            .filter(|scroll| names.iter().any(|n| inside(&scroll.path, n)))
            .max_by_key(|scroll| scroll.path.len())
            .map(|scroll| scroll.path),
    )
}

/// Add one view's rows to the ranking read so far. Views overlap: the view's first row must
/// already be in `merged`, and the rows they share must agree, or the reads do not line up.
fn merge_view(merged: &mut Vec<Row>, view: Vec<Row>) -> Result<(), ToolError> {
    let Some(first) = view.first() else {
        return Ok(());
    };
    let start = match merged.iter().position(|r| r.label == first.label) {
        Some(start) => start,
        None if merged.is_empty() => 0,
        None => {
            return Err(not_confirmed(
                STEP,
                format!(
                    "the ranking's view at {:?} did not overlap the rows read before",
                    first.label
                ),
            ));
        }
    };
    for (offset, row) in view.into_iter().enumerate() {
        match merged.get(start + offset) {
            Some(known) if known.label == row.label => {}
            Some(known) => {
                return Err(not_confirmed(
                    STEP,
                    format!(
                        "two views of the ranking disagree: {:?} and {:?} at one place",
                        known.label, row.label
                    ),
                ));
            }
            None => merged.push(row),
        }
    }
    Ok(())
}

/// Read the whole ranking by scrolling it from the top, then scroll back to the top. The tabs,
/// columns and category order come from the first view.
fn read_full(root: &str) -> Result<Lists, ToolError> {
    let Some(scroll) = ranking_scroll(root)? else {
        return read_lists(root);
    };
    let max = bridge::ui_set_value(&scroll, json!(0))?["max"]
        .as_f64()
        .unwrap_or(0.0);
    if max / LIST_STEP >= f64::from(LIST_VIEWS - 1) {
        return Err(not_confirmed(
            STEP,
            format!("the ranking scrolls further ({max}) than the views read cover"),
        ));
    }
    let mut first: Option<Lists> = None;
    let mut merged = Vec::new();
    scan_list(&scroll, LIST_STEP, LIST_VIEWS, || {
        let mut view = read_lists(root)?;
        merge_view(&mut merged, std::mem::take(&mut view.players))?;
        first.get_or_insert(view);
        Ok(None::<()>)
    })?;
    bridge::ui_set_value(&scroll, json!(0))?;
    let mut lists = first.unwrap_or_default();
    lists.players = merged;
    Ok(lists)
}

/// Scroll the ranking until `label`'s row is bound and return it, its buttons good for a press
/// at the offset left.
fn bind_row(root: &str, label: &str) -> Result<Option<Row>, ToolError> {
    let find_row = || -> Result<Option<Row>, ToolError> {
        Ok(read_lists(root)?
            .players
            .into_iter()
            .find(|r| r.label == label))
    };
    match ranking_scroll(root)? {
        Some(scroll) => scan_list(&scroll, LIST_STEP, LIST_VIEWS, find_row),
        None => find_row(),
    }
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
    let (index, listed) = match hits.as_slice() {
        [one] => *one,
        _ => {
            return Err(ToolError::invalid(
                format!(
                    "{STEP}: {} rows match {player:?} in the ranking",
                    hits.len()
                ),
                "Pass the player's full name as the ranking lists it.",
            )
            .with_details(json!({
                "ranking": before.players.iter().map(|p| &p.label).collect::<Vec<_>>(),
            })));
        }
    };
    let action = if up { "move_up" } else { "move_down" };
    let Some(row) = bind_row(root, &listed.label)? else {
        return Err(not_confirmed(
            STEP,
            format!("scrolled the ranking but found no row for {}", listed.label),
        ));
    };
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
    let Some(want) = (if up {
        index.checked_sub(1)
    } else {
        Some(index + 1)
    }) else {
        return Err(not_confirmed(
            STEP,
            format!(
                "{} heads the ranking yet shows an enabled up button",
                row.label
            ),
        ));
    };
    if !confirm {
        return Ok(json!({
            "changed": false,
            "action": action,
            "player": row.label,
            "rank_before": index + 1,
            "rank_after": want + 1,
            "note": "Nothing was moved: pass apply: true to move the player.",
        }));
    }
    press(button)?;
    let (done, after) = read_until(
        READ_BACK_TRIES,
        || read_full(root),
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

/// Move `category` one place up or down in the right-hand category-order list (#85).
/// The first entry (the set piece's taker) is fixed and refused cleanly.
fn move_category(
    root: &str,
    before: &Lists,
    category: &str,
    up: bool,
    confirm: bool,
) -> ToolResult {
    let hits: Vec<(usize, &Row)> = before
        .order
        .iter()
        .enumerate()
        .filter(|(_, c)| same_category(&c.label, category))
        .collect();
    let (index, row) = match hits.as_slice() {
        [one] => *one,
        _ => {
            return Err(ToolError::invalid(
                format!(
                    "{STEP}: {} rows match {category:?} in category_order",
                    hits.len()
                ),
                "Pass category as one of the categories in lists.category_order.",
            )
            .with_details(json!({
                "category_order": before.order.iter().map(|c| &c.label).collect::<Vec<_>>(),
            })));
        }
    };
    let action = if up { "move_up" } else { "move_down" };
    if row.fixed {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "{} is fixed in category order and cannot be moved",
                row.label
            ),
            "Choose another category from lists.category_order with fixed: false.",
        ));
    }
    let button = if up { &row.up } else { &row.down };
    let Some(button) = button.as_ref().filter(|b| b.enabled) else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "{} is {} movable entry in category order",
                row.label,
                if up {
                    "already the first"
                } else {
                    "already the last"
                },
            ),
            "Move the category the other way, or choose another category.",
        ));
    };
    let Some(want) = (if up {
        index.checked_sub(1)
    } else {
        Some(index + 1)
    }) else {
        return Err(not_confirmed(
            STEP,
            format!(
                "{} heads category order yet shows an enabled up button",
                row.label
            ),
        ));
    };
    if !confirm {
        return Ok(json!({
            "changed": false,
            "action": action,
            "category": row.label,
            "rank_before": index + 1,
            "rank_after": want + 1,
            "note": "Nothing was moved: pass apply: true to move the category.",
        }));
    }
    press(button)?;
    let (done, after) = read_until(
        READ_BACK_TRIES,
        || read_full(root),
        |l: &Lists| {
            l.order
                .get(want)
                .is_some_and(|c| same_category(&c.label, &row.label))
        },
    )?;
    if !done {
        return Err(not_confirmed(
            STEP,
            format!(
                "pressed {action} for category {} but category_order did not change",
                row.label
            ),
        ));
    }
    Ok(json!({
        "changed": true,
        "action": action,
        "category": row.label,
        "rank_before": index + 1,
        "rank_after": want + 1,
        "after": lists_json(&after),
    }))
}

/// How a drag changed a list of labels.
#[derive(Debug, PartialEq)]
enum Drag {
    /// The list reads as before.
    Unchanged,
    /// The list changed; `landed` is whether the dragged label now sits where the target did.
    Moved { landed: bool },
}

/// Compare a list of labels before and after dragging `source` onto `target`.
fn drag_outcome(before: &[String], after: &[String], source: &str, target: &str) -> Drag {
    if before == after {
        return Drag::Unchanged;
    }
    let landed = before
        .iter()
        .position(|l| l == target)
        .is_some_and(|at| after.get(at).is_some_and(|l| l == source));
    Drag::Moved { landed }
}

/// Drag the row of `source` onto the row of `target`: two players of the ranking, or (with
/// `categories`) two categories of the category order. Both rows must be bound at once, so the
/// ranking is scrolled to the source row and the target has to be in that view. Unproven live.
fn drag_rows(
    root: &str,
    before: &Lists,
    source: &str,
    target: &str,
    categories: bool,
    steps: Option<u64>,
    confirm: bool,
) -> ToolResult {
    let rows = if categories {
        &before.order
    } else {
        &before.players
    };
    let matches = |row: &Row, want: &str| {
        if categories {
            same_category(&row.label, want)
        } else {
            same_player(&row.label, want)
        }
    };
    let pick = |want: &str| -> Result<(usize, &Row), ToolError> {
        let hits: Vec<(usize, &Row)> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches(r, want))
            .collect();
        match hits.as_slice() {
            [one] => Ok(*one),
            _ => Err(ToolError::invalid(
                format!(
                    "{STEP}: {} rows match {want:?} in the {}",
                    hits.len(),
                    if categories {
                        "category order"
                    } else {
                        "ranking"
                    }
                ),
                "Pass the name as the list shows it.",
            )
            .with_details(json!({ "rows": rows.iter().map(|r| &r.label).collect::<Vec<_>>() }))),
        }
    };
    let ((from_at, from), (to_at, to)) = (pick(source)?, pick(target)?);
    if from_at == to_at {
        return Err(ToolError::invalid(
            format!("{STEP}: {source:?} and {target:?} are the same row"),
            "Pass two different rows.",
        ));
    }
    if let Some(fixed) = [from, to].into_iter().find(|r| r.fixed) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "{} is fixed in category order and cannot be dragged",
                fixed.label
            ),
            "Choose categories with fixed: false in lists.category_order.",
        ));
    }
    let kind = if categories { "category" } else { "player" };
    if !confirm {
        return Ok(json!({
            "changed": false,
            "action": "drag",
            (kind): from.label,
            "onto": to.label,
            "rank_before": from_at + 1,
            "onto_rank": to_at + 1,
            "note": "Nothing was dragged: pass apply: true to drag the row (synthetic pointer events, unproven live).",
        }));
    }
    // Bind both rows in one view: scroll the ranking to the source, then read the target there.
    let (from_row, to_row) = if categories {
        (from.row.clone(), to.row.clone())
    } else {
        let bound = bind_row(root, &from.label)?.ok_or_else(|| {
            not_confirmed(
                STEP,
                format!("scrolled the ranking but found no row for {}", from.label),
            )
        })?;
        let view = read_lists(root)?;
        let neighbour = view.players.into_iter().find(|r| r.label == to.label);
        (bound.row, neighbour.and_then(|r| r.row))
    };
    let (Some(from_row), Some(to_row)) = (from_row, to_row) else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "{} and {} are not both on screen: the ranking is virtualised",
                from.label, to.label
            ),
            "Drag between players that are close in the ranking, so one view binds both rows.",
        ));
    };
    let sent = bridge::ui_pointer_required(
        &from_row.path,
        None,
        "drag",
        Some(&to_row.path),
        steps,
        false,
    )?;
    let labels = |lists: &Lists| -> Vec<String> {
        let rows = if categories {
            &lists.order
        } else {
            &lists.players
        };
        rows.iter().map(|r| r.label.clone()).collect()
    };
    let was = labels(before);
    let (done, after) = read_until(
        READ_BACK_TRIES,
        || read_full(root),
        |l: &Lists| labels(l) != was,
    )?;
    if !done {
        return Err(not_confirmed(
            STEP,
            format!(
                "dragged {} onto {} but the {} did not change",
                from.label,
                to.label,
                if categories {
                    "category order"
                } else {
                    "ranking"
                }
            ),
        )
        .with_details(json!({ "pointer": sent })));
    }
    let landed = matches!(
        drag_outcome(&was, &labels(&after), &from.label, &to.label),
        Drag::Moved { landed: true }
    );
    Ok(json!({
        "changed": true,
        "action": "drag",
        (kind): from.label,
        "onto": to.label,
        "rank_before": from_at + 1,
        "onto_rank": to_at + 1,
        "landed_on_target": landed,
        "after": lists_json(&after),
        "pointer": sent,
    }))
}

/// Map an optional category name to its structural index in `SIDropdown_AskSetPieceCoachToAssign`:
/// row 0 assigns all categories; rows 1..=N correspond 1-to-1 with the popup's N category tabs
/// in any language (verified live in FM 27 on 2026-12-05).
fn coach_assign_option_index(
    categories: &[String],
    category: Option<&str>,
    option_count: usize,
) -> Result<(usize, String), ToolError> {
    if option_count == 0 {
        return Err(not_confirmed(
            STEP,
            format!("{COACH_ASSIGN_DROPDOWN} offered no options"),
        ));
    }
    let Some(want) = category else {
        return Ok((0, "all".into()));
    };
    let Some((idx, label)) = categories
        .iter()
        .enumerate()
        .find(|(_, c)| same_category(c, want))
    else {
        return Err(ToolError::invalid(
            format!("{STEP}: no category {want:?}"),
            "Pass category as one of the listed categories, or omit category to assign all categories.",
        )
        .with_details(json!({ "categories": categories })));
    };
    if option_count != categories.len() + 1 {
        return Err(not_confirmed(
            STEP,
            format!(
                "{COACH_ASSIGN_DROPDOWN} offered {option_count} options for {} categories",
                categories.len()
            ),
        ));
    }
    Ok((idx + 1, label.clone()))
}

/// Ask the set-piece coach to assign all categories (when `category` is `None`) or one category
/// via the popup footer's `SIDropdown_AskSetPieceCoachToAssign` (#85).
fn coach_assign(root: &str, before: &Lists, category: Option<&str>, confirm: bool) -> ToolResult {
    let dropdown = find(json!({ "name": COACH_ASSIGN_DROPDOWN, "under": root, "limit": 5 }))?
        .into_iter()
        .find(|el| el.shown)
        .ok_or_else(|| {
            not_confirmed(STEP, format!("the popup shows no {COACH_ASSIGN_DROPDOWN}"))
        })?;
    if !dropdown.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the ask-set-piece-coach-to-assign menu is disabled",
            "Reorder players or categories manually with move_up / move_down.",
        ));
    }
    press(&dropdown)?;
    let options = poll_for(MENU_TRIES, || {
        let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        else {
            return Ok(None);
        };
        let level = format!("{}/{}", menu.path, menu.children.saturating_sub(1));
        let opts: Vec<(String, Element)> =
            shown(json!({ "type": "SIText", "under": level, "limit": 20 }))?
                .into_iter()
                .filter_map(|el| plain(&el).map(|t| (t, el)))
                .collect();
        Ok((!opts.is_empty()).then_some(opts))
    })?
    .ok_or_else(|| not_confirmed(STEP, format!("{COACH_ASSIGN_DROPDOWN} did not open")))?;

    let category_names: Vec<String> = before.categories.iter().map(|(l, _)| l.clone()).collect();
    let option_labels: Vec<String> = options.iter().map(|(l, _)| l.clone()).collect();
    let (target_idx, scope) =
        match coach_assign_option_index(&category_names, category, options.len()) {
            Ok(found) => found,
            Err(err) => {
                let _ = press(&dropdown);
                return Err(err);
            }
        };
    let (target_label, target_el) = &options[target_idx];
    if !target_el.enabled {
        let _ = press(&dropdown);
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("coach-assign option {target_label:?} is disabled"),
            "Choose another category or reorder manually.",
        )
        .with_details(json!({ "options": option_labels })));
    }
    if !confirm {
        let _ = press(&dropdown);
        return Ok(json!({
            "changed": false,
            "action": "coach_assign",
            "scope": scope,
            "option": target_label,
            "options": option_labels,
            "lists": lists_json(before),
            "note": "Nothing was changed: pass apply: true to ask the set-piece coach to assign.",
        }));
    }

    press(target_el)?;
    wait_for_modal_and_handle(true)?;
    pause();
    let before_json = lists_json(before);
    let (_, after) = read_until(
        READ_BACK_TRIES,
        || read_full(root),
        |l: &Lists| lists_json(l) != before_json,
    )?;
    let after_json = lists_json(&after);
    Ok(json!({
        "applied": true,
        "changed": after_json != before_json,
        "action": "coach_assign",
        "scope": scope,
        "option": target_label,
        "before": before_json,
        "after": after_json,
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PriorityAction {
    Move(bool),
    CoachAssign,
    Drag,
}

/// The `game_set_piece_priorities` tool: read a category's ranking of the squad and the order of
/// the categories, move a player (or, with `category` and no `player`, a category) one place
/// up or down, drag one row onto another by synthetic pointer events (`drag`, unproven live), or
/// ask the set-piece coach to assign one or all categories (`coach_assign`).
/// The popup is closed again on every way out.
pub fn set_piece_priorities(arguments: &Value) -> ToolResult {
    let text = |key: &str| {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let action = text("action");
    let player = text("player");
    let category = text("category");
    let parsed_action = match action {
        None => None,
        Some("move_up") => Some(PriorityAction::Move(true)),
        Some("move_down") => Some(PriorityAction::Move(false)),
        Some("coach_assign") => Some(PriorityAction::CoachAssign),
        Some("drag") => Some(PriorityAction::Drag),
        Some(other) => {
            return Err(ToolError::invalid(
                format!("unknown action {other:?}"),
                "Pass action as move_up, move_down, drag or coach_assign.",
            ));
        }
    };
    if matches!(parsed_action, Some(PriorityAction::Move(_)))
        && player.is_none()
        && category.is_none()
    {
        return Err(ToolError::invalid(
            "player or category is required with move_up / move_down",
            "Pass player to move a player in the ranking, or category (without player) to reorder category_order.",
        ));
    }
    let to_player = text("to_player");
    let to_category = text("to_category");
    if parsed_action == Some(PriorityAction::Drag) {
        let ok = match (player, to_player, category, to_category) {
            (Some(_), Some(_), _, None) => true,
            (None, None, Some(_), Some(_)) => true,
            _ => false,
        };
        if !ok {
            return Err(ToolError::invalid(
                "drag needs player with to_player, or category with to_category (and no player)",
                "Pass player and to_player to drag one ranking row onto another, or category and to_category to drag in category_order.",
            ));
        }
    }
    let steps = arguments.get("steps").and_then(Value::as_u64);
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let tool = open_set_pieces_tool()?;
    refuse_delegated_set_pieces(&tool)?;
    // Show the asked set piece and scenario (or read what is shown) before the popup covers them.
    let mut switch = serde_json::Map::new();
    for key in ["set_piece_type", "scenario"] {
        if let Some(value) = arguments.get(key) {
            switch.insert(key.into(), value.clone());
        }
    }
    let shown = set_pieces_manage(&Value::Object(switch))?;
    let state = shown.get("after").unwrap_or(&shown["state"]).clone();
    let root = open_popup()?;
    let result = (|| {
        if let Some(cat) = category
            && (!matches!(
                parsed_action,
                Some(PriorityAction::Move(_) | PriorityAction::Drag)
            ) || player.is_some())
        {
            choose_category(&root, cat)?;
        }
        let before = read_full(&root)?;
        match (parsed_action, player, category) {
            (Some(PriorityAction::Move(up)), Some(player), _) => {
                move_player(&root, &before, player, up, confirm)
            }
            (Some(PriorityAction::Move(up)), None, Some(cat)) => {
                move_category(&root, &before, cat, up, confirm)
            }
            (Some(PriorityAction::Drag), Some(player), _) => drag_rows(
                &root,
                &before,
                player,
                to_player.unwrap_or_default(),
                false,
                steps,
                confirm,
            ),
            (Some(PriorityAction::Drag), None, Some(cat)) => drag_rows(
                &root,
                &before,
                cat,
                to_category.unwrap_or_default(),
                true,
                steps,
                confirm,
            ),
            (Some(PriorityAction::CoachAssign), _, cat) => {
                coach_assign(&root, &before, cat, confirm)
            }
            _ => Ok(json!({ "changed": false, "lists": lists_json(&before) })),
        }
    })();
    let closed = close_popup(&root);
    let mut reply = result?;
    reply["popup_closed"] = json!(closed?);
    reply["set_piece_type"] = state["set_piece_type"].clone();
    reply["scenario"] = state["scenario"].clone();
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use crate::game::ui::fake;

    #[test]
    fn coach_assign_option_index_maps_all_and_each_category_structurally() {
        let cats = vec![
            "Aerial Threats".into(),
            "Box Threats".into(),
            "Creators".into(),
            "Recovery Defenders".into(),
        ];
        assert_eq!(
            coach_assign_option_index(&cats, None, 5).unwrap(),
            (0, "all".into())
        );
        assert_eq!(
            coach_assign_option_index(&cats, Some("creators"), 5).unwrap(),
            (3, "Creators".into())
        );
        assert_eq!(
            coach_assign_option_index(&cats, Some("Aerial Threats"), 5).unwrap(),
            (1, "Aerial Threats".into())
        );
        let unknown = coach_assign_option_index(&cats, Some("Unknown"), 5).unwrap_err();
        assert_eq!(unknown.code, Code::InvalidArgument);
        let mismatch = coach_assign_option_index(&cats, Some("Creators"), 3).unwrap_err();
        assert_eq!(mismatch.code, Code::NotConfirmed);
    }

    /// The popup with a three-player ranking and a three-category order; a drag moves the
    /// dragged label to the target's place when `drags`.
    struct Popup {
        players: Vec<&'static str>,
        order: Vec<&'static str>,
        drags: bool,
        pointer: Vec<Value>,
    }

    impl Popup {
        fn new(drags: bool) -> Self {
            Self {
                players: vec!["Ana Silva", "Bruno Costa", "Carlos Dias"],
                order: vec!["Marcador de Cantos", "Criadores", "Ameaças Aéreas"],
                drags,
                pointer: Vec::new(),
            }
        }

        fn elements(&self) -> Vec<Value> {
            let mut elements = Vec::new();
            for (i, name) in self.players.iter().enumerate() {
                let row = format!("0/1/p{i}");
                elements.push(fake::element(
                    &row,
                    Some(ROW),
                    "FMDraggableObject",
                    None,
                    &[],
                ));
                elements.push(fake::element(
                    &format!("{row}/n"),
                    Some("primary-text"),
                    "SIText",
                    Some(name),
                    &[ROW],
                ));
            }
            for (i, name) in self.order.iter().enumerate() {
                let row = format!("0/1/c{i}");
                elements.push(fake::element(
                    &row,
                    Some(ROW),
                    "FMDraggableObject",
                    None,
                    &[],
                ));
                let mut text =
                    fake::element(&format!("{row}/t"), None, "SIText", Some(name), &[ROW]);
                text["enabled"] = json!(i != 0);
                elements.push(text);
            }
            elements
        }

        fn drag(&mut self, from: &str, to: &str) {
            let list = |path: &str| path.rsplit('/').next().unwrap().to_string();
            let (from, to) = (list(from), list(to));
            let index = |s: &str| s[1..].parse::<usize>().unwrap();
            let rows = if from.starts_with('p') {
                &mut self.players
            } else {
                &mut self.order
            };
            let moved = rows.remove(index(&from));
            rows.insert(index(&to), moved);
        }

        fn answer(&mut self, line: &str) -> String {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "ui_find" => fake::find(&self.elements(), &request),
                "ui_pointer" => {
                    self.pointer.push(request.clone());
                    if self.drags {
                        self.drag(
                            request["path"].as_str().unwrap(),
                            request["to_path"].as_str().unwrap(),
                        );
                    }
                    json!({ "sent": ["PointerDownEvent", "PointerUpEvent"], "failed": [] })
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        }
    }

    fn serve(popup: Popup) -> (ScriptedServer, Arc<Mutex<Popup>>) {
        let popup = Arc::new(Mutex::new(popup));
        let shared = Arc::clone(&popup);
        let server = ScriptedServer::start(move |line| shared.lock().unwrap().answer(line));
        (server, popup)
    }

    fn pointer_requests(server: &ScriptedServer) -> Vec<Value> {
        server
            .requests()
            .into_iter()
            .filter(|request| request["op"] == json!("ui_pointer"))
            .collect()
    }

    #[test]
    fn drag_outcome_tells_unchanged_from_moved_and_landed() {
        let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let before = list(&["a", "b", "c"]);
        assert_eq!(drag_outcome(&before, &before, "a", "c"), Drag::Unchanged);
        assert_eq!(
            drag_outcome(&before, &list(&["b", "c", "a"]), "a", "c"),
            Drag::Moved { landed: true }
        );
        assert_eq!(
            drag_outcome(&before, &list(&["c", "b", "a"]), "a", "b"),
            Drag::Moved { landed: false }
        );
    }

    #[test]
    fn a_dry_run_drag_plans_and_sends_no_pointer_event() {
        let (server, _popup) = serve(Popup::new(true));
        let _env = BridgeEnv::set(server.addr());
        let before = read_full("0/1").unwrap();
        let reply = drag_rows(
            "0/1",
            &before,
            "Ana Silva",
            "Carlos Dias",
            false,
            None,
            false,
        )
        .unwrap();
        assert_eq!(reply["changed"], json!(false));
        assert_eq!(reply["player"], json!("Ana Silva"));
        assert_eq!(reply["onto"], json!("Carlos Dias"));
        assert!(pointer_requests(&server).is_empty());
    }

    #[test]
    fn a_player_is_dragged_onto_another_and_the_ranking_read_back() {
        let (server, _popup) = serve(Popup::new(true));
        let _env = BridgeEnv::set(server.addr());
        let before = read_full("0/1").unwrap();
        let reply = drag_rows(
            "0/1",
            &before,
            "Ana Silva",
            "Carlos Dias",
            false,
            Some(4),
            true,
        )
        .unwrap();
        assert_eq!(reply["changed"], json!(true));
        assert_eq!(reply["landed_on_target"], json!(true));
        assert_eq!(reply["after"]["ranking"][2]["player"], json!("Ana Silva"));
        let drags = pointer_requests(&server);
        assert_eq!(drags.len(), 1);
        assert_eq!(drags[0]["path"], json!("0/1/p0"));
        assert_eq!(drags[0]["to_path"], json!("0/1/p2"));
        assert_eq!(drags[0]["action"], json!("drag"));
        assert_eq!(drags[0]["steps"], json!(4));
    }

    #[test]
    fn a_category_is_dragged_in_the_category_order() {
        let (server, _popup) = serve(Popup::new(true));
        let _env = BridgeEnv::set(server.addr());
        let before = read_full("0/1").unwrap();
        let reply = drag_rows(
            "0/1",
            &before,
            "Ameaças Aéreas",
            "Criadores",
            true,
            None,
            true,
        )
        .unwrap();
        assert_eq!(reply["changed"], json!(true));
        assert_eq!(reply["category"], json!("Ameaças Aéreas"));
        assert_eq!(
            reply["after"]["category_order"][1]["category"],
            json!("Ameaças Aéreas")
        );
    }

    #[test]
    fn the_fixed_taker_category_is_not_dragged() {
        let (server, _popup) = serve(Popup::new(true));
        let _env = BridgeEnv::set(server.addr());
        let before = read_full("0/1").unwrap();
        let fixed = drag_rows(
            "0/1",
            &before,
            "Criadores",
            "Marcador de Cantos",
            true,
            None,
            true,
        )
        .unwrap_err();
        assert_eq!(fixed.code, Code::PreconditionFailed);
        assert!(pointer_requests(&server).is_empty());
    }

    #[test]
    fn a_drag_that_leaves_the_lists_as_they_were_is_not_confirmed() {
        let (server, _popup) = serve(Popup::new(false));
        let _env = BridgeEnv::set(server.addr());
        let before = read_full("0/1").unwrap();
        let error = drag_rows(
            "0/1",
            &before,
            "Ana Silva",
            "Bruno Costa",
            false,
            None,
            true,
        )
        .unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert_eq!(pointer_requests(&server).len(), 1);
    }

    #[test]
    fn a_drag_with_an_unknown_or_identical_row_sends_nothing() {
        let (server, _popup) = serve(Popup::new(true));
        let _env = BridgeEnv::set(server.addr());
        let before = read_full("0/1").unwrap();
        for target in ["Nobody Here", "Ana Silva"] {
            let error =
                drag_rows("0/1", &before, "Ana Silva", target, false, None, true).unwrap_err();
            assert_eq!(error.code, Code::InvalidArgument, "{target}");
        }
        assert!(pointer_requests(&server).is_empty());
    }

    #[test]
    fn an_older_plugin_without_ui_pointer_refuses_the_drag_precisely() {
        let server = ScriptedServer::start(|line| {
            let request: Value = serde_json::from_str(line).unwrap();
            if request["op"] == json!("ui_pointer") {
                return json!({"id": id_of(line), "ok": false,
                    "error": "NotSupportedException: unknown op 'ui_pointer'"})
                .to_string();
            }
            let result = fake::find(&Popup::new(true).elements(), &request);
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let before = read_full("0/1").unwrap();
        let error = drag_rows(
            "0/1",
            &before,
            "Ana Silva",
            "Bruno Costa",
            false,
            None,
            true,
        )
        .unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
        assert!(error.message.contains("ui_pointer"), "{}", error.message);
    }
}
