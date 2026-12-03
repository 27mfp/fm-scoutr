//! The player report's "Acções" menu: every action the game offers on one player, read as a tree
//! and run by its path of labels.
//!
//! The button is a `PluginContextMenuBindings`; the plugin opens it through its manipulator's
//! shortcut path, and presses an entry through `EntryElement.HandleSelection`. Each open level of
//! the cascading menu is one child of the shared `FloatingElement`. A folder opens its level on
//! hover, a leaf does nothing on hover, so the menu is read by hovering alone; only running an
//! action presses one, and only with `confirm: true`.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::club::wait_for_modal_and_handle;
use crate::game::recruitment::{open_player, same_player};
use crate::game::ui::{
    Element, MENU_TRIES, find, matches_any, not_confirmed, open_panels, plain, poll_for, press,
    shown, wait_for,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// The shared host of every open dropdown and context menu level.
const MENU: &str = "FloatingElement";
/// The player report banner's actions button sits in this frame.
const FRAME_ACTIONS: &str = "FrameActions";
const ACTIONS_LABELS: [&str; 2] = ["acções", "actions"];
const ENTRY: &str = "EntryElement";
const BACK_BUTTON: &str = "BackButton";
const STEP: &str = "player action";
/// How the plugin reports running a menu item's action (`UiControl.PressControl`).
const RUN_VIA: &str = "MenuEntry.HandleInteraction";

/// One open level of the menu: its entries, each with its label.
struct Level {
    entries: Vec<(String, Element)>,
}

impl Level {
    fn labels(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|(label, _)| label.clone())
            .collect()
    }

    /// The entry labelled exactly `want`, ignoring case and surrounding space. Never a partial
    /// match: two entries can share words ("Dispensar" and "Dispensar no final do contracto") and
    /// differ in what they do, so the caller names one of the labels a read of the menu returned.
    fn find(&self, want: &str) -> Option<&(String, Element)> {
        let want = want.trim().to_lowercase();
        self.entries
            .iter()
            .find(|(label, _)| label.trim().to_lowercase() == want)
    }

    /// The labels that contain `want` or that `want` contains, to point a caller at the one it
    /// meant when `find` has no exact match.
    fn similar(&self, want: &str) -> Vec<String> {
        let want = want.trim().to_lowercase();
        if want.is_empty() {
            return Vec::new();
        }
        self.entries
            .iter()
            .map(|(label, _)| label)
            .filter(|label| {
                let label = label.trim().to_lowercase();
                label.contains(&want) || want.contains(&label)
            })
            .cloned()
            .collect()
    }
}

/// The menu host and how many levels it shows, or `None` while it is closed.
fn menu() -> Result<Option<Element>, ToolError> {
    Ok(find(json!({ "name": MENU, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown && el.children > 0))
}

/// The entries of open level `index` (0 is the menu itself), in order, without the title entry
/// that repeats the player's name.
fn level(index: usize, player: &str) -> Result<Option<Level>, ToolError> {
    let Some(host) = menu()? else {
        return Ok(None);
    };
    if host.children <= index {
        return Ok(None);
    }
    let under = format!("{}/{index}", host.path);
    let mut entries = Vec::new();
    for entry in find(json!({ "type": ENTRY, "under": under, "limit": 60 }))? {
        if !entry.shown {
            continue;
        }
        let Some(label) = shown(json!({ "type": "SIText", "under": entry.path, "limit": 3 }))?
            .iter()
            .find_map(plain)
        else {
            continue;
        };
        if index == 0 && same_player(&label, player) {
            continue;
        }
        entries.push((label, entry));
    }
    Ok(Some(Level { entries }))
}

/// Open the player report's actions menu.
fn open_actions(player: &str) -> Result<Level, ToolError> {
    let button = wait_for(STEP, "the Acções button on the player report", || {
        for label in ACTIONS_LABELS {
            if let Some(button) = shown(json!({ "type": "SIText", "text": label, "limit": 20 }))?
                .into_iter()
                .find(|el| {
                    el.under(FRAME_ACTIONS)
                        && plain(el).is_some_and(|text| matches_any(&text, &ACTIONS_LABELS))
                })
            {
                return Ok(Some(button));
            }
        }
        Ok(None)
    })?;
    press(&button)?;
    wait_for(STEP, "the Acções menu opening", || {
        Ok(level(0, player)?.filter(|level| !level.entries.is_empty()))
    })
}

/// Hover `entry` of level `index` and return the level it opens, or `None` for a leaf. A level
/// counts as opened by this hover only when its entries differ from the ones open before it.
fn open_folder(index: usize, entry: &Element, player: &str) -> Result<Option<Level>, ToolError> {
    let before = level(index + 1, player)?.map(|level| level.labels());
    bridge::ui_hover(&entry.path, None)?;
    poll_for(MENU_TRIES, || {
        Ok(level(index + 1, player)?
            .filter(|level| !level.entries.is_empty() && Some(level.labels()) != before))
    })
}

/// Close the menu: the report's back button closes it along with the report.
fn close_menu() -> Result<(), ToolError> {
    if let Some(back) = shown(json!({ "name": BACK_BUTTON, "limit": 3 }))?
        .into_iter()
        .next()
    {
        press(&back)?;
        let _ = poll_for(MENU_TRIES, || Ok(menu()?.is_none().then_some(())))?;
    }
    Ok(())
}

/// Read the menu: every entry of the first level and, for each folder, the entries it lists.
fn read_tree(top: &Level, player: &str) -> Result<Vec<Value>, ToolError> {
    let mut tree = Vec::new();
    for (label, entry) in &top.entries {
        let children = open_folder(0, entry, player)?;
        tree.push(match children {
            Some(children) => json!({
                "action": label,
                "enabled": entry.enabled,
                "children": children
                    .entries
                    .iter()
                    .map(|(label, entry)| json!({ "action": label, "enabled": entry.enabled }))
                    .collect::<Vec<_>>(),
            }),
            None => json!({ "action": label, "enabled": entry.enabled }),
        });
    }
    Ok(tree)
}

/// The `game_player_action` tool: open a player's report and its "Acções" menu, then either read
/// the menu (no `path`) or walk `path` to an action and run it (`confirm: true`) or only check it
/// is offered and enabled (`confirm: false`, the default).
pub fn player_action(arguments: &Value) -> ToolResult {
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player is required",
                "Pass the player's name, for example from save_squad_list.",
            )
        })?;
    let path: Vec<String> = match arguments.get("path") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .ok_or_else(|| {
                        ToolError::invalid(
                            "each path step must be a non-empty string",
                            "Pass path as labels from the menu, e.g. [\"Contrato\", \"Dispensar no final do contracto\"].",
                        )
                    })
            })
            .collect::<Result<_, _>>()?,
        Some(_) => {
            return Err(ToolError::invalid(
                "path must be an array of labels",
                "Pass path as labels from the menu, e.g. [\"Contrato\", \"Dispensar no final do contracto\"].",
            ));
        }
    };
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let shown_name = open_player(player)?;
    let top = open_actions(&shown_name)?;

    if path.is_empty() {
        let tree = read_tree(&top, &shown_name)?;
        close_menu()?;
        return Ok(json!({
            "player": shown_name,
            "actions": tree,
            "note": "Run one with path set to its labels, e.g. [folder, action], and confirm: true.",
        }));
    }

    let mut current = top;
    let mut walked: Vec<String> = Vec::new();
    for (depth, step) in path.iter().enumerate() {
        let Some((label, entry)) = current.find(step).cloned() else {
            let offered = current.labels();
            let similar = current.similar(step);
            close_menu()?;
            return Err(ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!("no action labelled exactly {step:?} under {walked:?} for {shown_name}"),
                "Each path step must be a whole label as the menu shows it; call game_player_action without path to read the menu.",
            )
            .with_details(json!({ "offered": offered, "similar": similar })));
        };
        walked.push(label.clone());
        let last = depth + 1 == path.len();
        if !last {
            match open_folder(depth, &entry, &shown_name)? {
                Some(next) => current = next,
                None => {
                    close_menu()?;
                    return Err(ToolError::invalid(
                        format!("{label:?} is an action, not a folder, for {shown_name}"),
                        "End the path at this label to run it.",
                    ));
                }
            }
            continue;
        }
        if !entry.enabled {
            close_menu()?;
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!("{walked:?} is offered for {shown_name} but disabled"),
                "The game does not allow this action now; read the menu for what it does allow.",
            ));
        }
        if let Some(children) = open_folder(depth, &entry, &shown_name)? {
            let offered = children.labels();
            close_menu()?;
            return Err(ToolError::invalid(
                format!("{label:?} is a folder for {shown_name}; pick one of its actions"),
                "Add one of the offered labels to path.",
            )
            .with_details(json!({ "offered": offered })));
        }
        if !confirm {
            close_menu()?;
            return Ok(json!({
                "player": shown_name,
                "path": walked,
                "offered": true,
                "ran": false,
                "note": "Dry run: the action is offered and enabled. Call again with confirm: true to run it.",
            }));
        }
        let before = open_panels()?;
        // The plugin runs an item through its own HandleInteraction and says so; any other way
        // of pressing it only highlights the entry, so the action did not run.
        let via = press(&entry)?["via"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if via != RUN_VIA {
            close_menu()?;
            return Err(not_confirmed(
                STEP,
                format!("pressing {walked:?} went through {via:?}, which does not run an action"),
            ));
        }
        let (dialog_title, dialog_message, dialog_closed) = wait_for_modal_and_handle(true)?;
        let after = open_panels()?;
        let opened: Vec<String> = after
            .iter()
            .filter(|panel| !before.contains(panel))
            .cloned()
            .collect();
        return Ok(json!({
            "player": shown_name,
            "path": walked,
            "offered": true,
            "ran": true,
            "dialog_title": dialog_title,
            "dialog_message": dialog_message,
            "dialog_confirmed": dialog_closed,
            "opened_panels": opened,
        }));
    }
    Err(not_confirmed(STEP, "the path ended without an action"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(label: &str) -> (String, Element) {
        let element = Element::parse(&json!({ "path": format!("m/{label}"), "shown": true }));
        (label.to_string(), element)
    }

    fn contract() -> Level {
        Level {
            entries: vec![
                entry("Dispensar"),
                entry("Dispensar no final do contracto"),
                entry("Oferecer Novo Contrato"),
            ],
        }
    }

    #[test]
    fn a_step_matches_a_whole_label_ignoring_case_and_space() {
        let level = contract();
        let (label, _) = level.find("  dispensar NO FINAL do contracto ").unwrap();
        assert_eq!(label, "Dispensar no final do contracto");
        let (label, _) = level.find("dispensar").unwrap();
        assert_eq!(label, "Dispensar");
    }

    #[test]
    fn a_partial_label_runs_nothing_and_names_the_labels_it_could_mean() {
        let level = Level {
            entries: vec![
                entry("Dispensar no final do contracto"),
                entry("Dispensar por mútuo acordo"),
                entry("Oferecer Novo Contrato"),
            ],
        };
        assert!(level.find("Dispensar").is_none());
        assert!(level.find("final do contracto").is_none());
        assert_eq!(
            level.similar("dispensar"),
            vec![
                "Dispensar no final do contracto",
                "Dispensar por mútuo acordo"
            ]
        );
        assert!(level.similar("Transferir").is_empty());
    }
}
