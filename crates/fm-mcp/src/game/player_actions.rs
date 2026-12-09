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
use crate::game::club::{
    MODAL_DIALOG, Modal, answer_modal, answer_modal_chain, open_transfer_clauses_card,
    wait_for_modal, wait_for_modal_and_handle,
};
use crate::game::labels;
use crate::game::recruitment::{open_player, same_player};
use crate::game::ui::{
    self, Element, MENU_TRIES, find, not_confirmed, open_panels, plain, poll_for, press, shown,
    wait_for,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// The shared host of every open dropdown and context menu level.
const MENU: &str = "FloatingElement";
/// The player report banner's actions button sits in this frame.
const FRAME_ACTIONS: &str = "FrameActions";
const ENTRY: &str = "EntryElement";
const BACK_BUTTON: &str = "BackButton";
const STEP: &str = "player action";
/// How the plugin reports running a menu item's action (`UiControl.PressControl`).
const RUN_VIA: &str = "MenuEntry.HandleInteraction";
/// The menu folder holding a player's transfer actions (mapped in `label_ids.rs`).
const TRANSFER_FOLDER: [&str; 1] = ["Transferência"];
/// The transfer folder's entry that withdraws the club's offer for the player. It is listed only
/// while an offer is out. Resolved via `PersonWithdrawPlayerTransferOffer` (`ui_bindings`) first,
/// falling back to its Portuguese and English text on an older bridge.
pub(crate) const WITHDRAW_ENTRY: [&str; 2] = [
    "Cancelar Proposta de Transferência",
    "Withdraw Transfer Offer",
];
const WITHDRAW_ACTION_ID: &str = "PersonWithdrawPlayerTransferOffer";
const WITHDRAW_STEP: &str = "withdraw transfer offer";
/// The transfer folder's entry that ends a loan early. FM27 exposes both recalling a player out
/// on loan ("Retornar do Empréstimo" / "Recall From Loan", `ActionData["0x7265636c"]` / `"recl"` =
/// `true`) and terminating a loan in ("Terminar Empréstimo" / "Terminate Loan", `"recl"` = `false`)
/// under the single `ActionID` `PersonRecallPlayerFromLoan` (live 2026-12-04 & 2026-12-09).
pub(crate) const RECALL_ENTRY: [&str; 2] = ["Retornar do Empréstimo", "Recall From Loan"];
pub(crate) const TERMINATE_LOAN_ENTRY: [&str; 2] = ["Terminar Empréstimo", "Terminate Loan"];
const RECALL_ACTION_ID: &str = "PersonRecallPlayerFromLoan";
/// FourCC `"recl"` in `PersonRecallPlayerFromLoan`'s `ActionData`: `true` for recalling a player
/// loaned out, `false` for terminating a loan in (seen live 2026-12-09 on Lyle Foster).
const LOAN_RECALL_FLAG: &str = "0x7265636c";
const RECALL_STEP: &str = "recall from loan";
/// The transfer folder's entry that opens the transfer offer card as an offer of the player to
/// other clubs. It is gone from the folder while an earlier offer of him awaits the clubs' answers,
/// and back once they answered (live 2026-12-04). Resolved via `PersonOfferToClubs` first.
pub(crate) const OFFER_TO_CLUBS_ENTRY: [&str; 2] =
    ["Oferecer via TransferRoom", "Offer via TransferRoom"];
const OFFER_TO_CLUBS_ACTION_ID: &str = "PersonOfferToClubs";
const OFFER_TO_CLUBS_STEP: &str = "offer to clubs";
/// The menu folder holding a player's contract actions (mapped in `label_ids.rs`).
const CONTRACT_FOLDER: [&str; 1] = ["Contrato"];
/// The contract folder's entry that triggers the extension clause of an own player's contract,
/// one the club may run at its option. It asks first ("Activar cláusula de prolongamento do
/// contrato por 1 ano(s) para …?") and is gone once run (live 2026-12-04). Resolved via
/// `PersonTriggerAutoExtendContractClause` first.
pub(crate) const EXTENSION_ENTRY: [&str; 2] = [
    "Activar Cláusula de Prolongamento do Contrato",
    "Trigger Contract Extension Clause",
];
const EXTENSION_ACTION_ID: &str = "PersonTriggerAutoExtendContractClause";
/// The transfer folder's entry that offers another club the buy-back price of a player the club
/// sold with a buy-back clause. It asks first ("Tem a certeza que quer recomprar … ao … por
/// 2,5M €?"); once accepted the offer is out and the folder lists the withdraw entry instead. The
/// folder listed it when the report was opened from the transfer clauses card, again after the
/// offer was withdrawn, and often not when opened elsewhere (live 2026-12-04). Resolved via
/// `MakeBuyBackOffer` first.
pub(crate) const BUY_BACK_ENTRY: [&str; 2] = ["Fazer Proposta de Recompra", "Make Buy Back Offer"];
const BUY_BACK_ACTION_ID: &str = "MakeBuyBackOffer";
const CLAUSE_STEP: &str = "activate clause";

/// Resolve the menu labels to match for `action_id`: calls `ui::subtab_action_label(action_id)`
/// first and prepends any returned live label ahead of `fallback` (deduplicated
/// case-insensitively). Falls back cleanly to `fallback` when `ui_bindings` is unsupported or the
/// action is not exposed in the current screen's subtabs.
pub(crate) fn resolve_action_labels(
    action_id: &str,
    fallback: &[&str],
) -> Result<Vec<String>, ToolError> {
    let mut out = Vec::with_capacity(fallback.len() + 1);
    if let Some(live) = ui::subtab_action_label(action_id)? {
        let trimmed = live.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
        }
    }
    for &entry in fallback {
        if !out
            .iter()
            .any(|seen| labels::norm(seen) == labels::norm(entry))
        {
            out.push(entry.to_string());
        }
    }
    Ok(out)
}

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

/// Open the player report's actions menu via the unique `SIText` inside `FrameActions`.
fn open_actions(player: &str) -> Result<Level, ToolError> {
    let button = wait_for(STEP, "the actions button in FrameActions", || {
        let Some(frame) = shown(json!({ "name": FRAME_ACTIONS, "limit": 5 }))?
            .into_iter()
            .next()
        else {
            return Ok(None);
        };
        Ok(
            shown(json!({ "type": "SIText", "under": frame.path, "limit": 5 }))?
                .into_iter()
                .next(),
        )
    })?;
    press(&button)?;
    wait_for(STEP, "the actions menu opening", || {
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
            "note": "Run one with path set to its labels, e.g. [folder, action], and apply: true.",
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
                "note": "Dry run: the action is offered and enabled. Call again with apply: true to run it.",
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
        let (dialog_title, dialog_message, dialog_closed, followup_dialog) =
            answer_action_dialog()?;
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
            "followup_dialog": followup_dialog,
            "opened_panels": opened,
        }));
    }
    Err(not_confirmed(STEP, "the path ended without an action"))
}

/// An action's dialog as answered: title, message, whether every dialog closed, the follow-up.
type ActionDialog = (Option<String>, Option<String>, bool, Option<Value>);

/// Answer the dialog an action raised, if any: its title, its message, whether every dialog is
/// closed, and the dialog that replaced it. A Yes/No question may be replaced at once by an
/// informational notice ("Período de Experiência?" then "Teste Proposto … [Ok]", live
/// 2026-12-09), which is acknowledged too; a follow-up that asks another question is reported
/// with `closed: false` and left for the caller to answer.
fn answer_action_dialog() -> Result<ActionDialog, ToolError> {
    let Some(modal) = wait_for_modal()? else {
        return Ok((None, None, false, None));
    };
    let (closed, followup) = answer_modal_chain(&modal, true)?;
    let followup = followup
        .map(|next| json!({ "title": next.title, "message": next.message, "closed": closed }));
    Ok((modal.title, modal.message, closed, followup))
}

/// The entry of the transfer folder that withdraws an offer, if the folder lists one.
#[cfg(test)]
fn withdraw_entry(folder: &Level) -> Option<&(String, Element)> {
    entry_named(folder, &WITHDRAW_ENTRY)
}

/// Open `player`'s menu and its transfer folder, and return the folder. The menu is left open on
/// success and closed on error.
fn open_transfer_folder(player: &str) -> Result<Level, ToolError> {
    let top = open_actions(player)?;
    let Some((_, folder)) = top
        .entries
        .iter()
        .find(|(label, _)| labels::is_label(label, &TRANSFER_FOLDER))
    else {
        let offered = top.labels();
        close_menu()?;
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!("the actions menu of {player} has no transfer folder"),
            "Read the menu with game_player_action to see what it offers.",
        )
        .with_details(json!({ "offered": offered })));
    };
    let Some(folder) = open_folder(0, folder, player)? else {
        close_menu()?;
        return Err(not_confirmed(
            WITHDRAW_STEP,
            format!("hovering the transfer folder of {player}'s menu opened nothing"),
        ));
    };
    Ok(folder)
}

/// How many times the menu is read after a withdrawal before the offer counts as still out.
const READ_BACK_TRIES: usize = 3;

/// Whether `player`'s transfer menu still lists the withdraw entry, read up to
/// [`READ_BACK_TRIES`] times until it is gone. Each read opens the report and its menu afresh and
/// closes the menu after.
fn still_out(player: &str, wanted: &[String]) -> Result<bool, ToolError> {
    for _ in 0..READ_BACK_TRIES {
        if menu()?.is_some() {
            close_menu()?;
        }
        let shown_name = open_player(player)?;
        let folder = open_transfer_folder(&shown_name)?;
        close_menu()?;
        if entry_named(&folder, wanted).is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The `game_transfer_offer_withdraw` tool: withdraw the club's outgoing offer for a player
/// through his report's transfer menu. `confirm: false` (the default) only checks an offer is out
/// and can be withdrawn, pressing nothing; `confirm: true` runs the entry, accepts the game's
/// question, and reads the menu again until the entry is gone.
pub fn transfer_offer_withdraw(arguments: &Value) -> ToolResult {
    let name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "name is required",
                "Pass the player's name, for example from game_transfer_activity_read.",
            )
        })?;
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let shown_name = open_player(name)?;
    let wanted = resolve_action_labels(WITHDRAW_ACTION_ID, &WITHDRAW_ENTRY)?;
    let folder = open_transfer_folder(&shown_name)?;
    let Some((label, entry)) = entry_named(&folder, &wanted).cloned() else {
        let offered = folder.labels();
        close_menu()?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the transfer menu of {shown_name} lists no withdraw entry it recognises, so no offer for him is out or its entry reads in another language"
            ),
            "Check the offers with game_transfer_activity_read; the entry is matched by its Portuguese or English label.",
        )
        .with_details(json!({ "offered": offered })));
    };
    if !entry.enabled {
        close_menu()?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{label:?} is listed for {shown_name} but disabled"),
            "The game does not allow withdrawing this offer now.",
        ));
    }
    if !confirm {
        close_menu()?;
        return Ok(json!({
            "player": shown_name,
            "entry": label,
            "offer_out": true,
            "withdrawn": false,
            "note": "Dry run: an offer is out and can be withdrawn. Call again with apply: true to withdraw it.",
        }));
    }
    let via = press(&entry)?["via"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if via != RUN_VIA {
        close_menu()?;
        return Err(not_confirmed(
            WITHDRAW_STEP,
            format!("pressing {label:?} went through {via:?}, which does not run an action"),
        ));
    }
    // From here the entry was run: every failure says so, with what the game asked.
    let pressed = |message: String, dialog: &(Option<String>, Option<String>, bool)| {
        ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            message,
            "The entry was pressed. Check whether the offer is out with game_transfer_activity_read before trying again.",
        )
        .with_details(json!({
            "step": WITHDRAW_STEP,
            "pressed": label,
            "dialog_title": dialog.0,
            "dialog_message": dialog.1,
            "dialog_confirmed": dialog.2,
        }))
    };
    let dialog = wait_for_modal_and_handle(true).map_err(|error| {
        pressed(
            format!("answering the game's question failed: {}", error.message),
            &(None, None, false),
        )
    })?;
    if dialog.0.is_some() && !dialog.2 {
        return Err(pressed(
            "the game's question did not close after it was accepted".into(),
            &dialog,
        ));
    }
    match still_out(&shown_name, &wanted) {
        Ok(false) => {}
        Ok(true) => {
            return Err(pressed(
                format!(
                    "after {label:?} the transfer menu of {shown_name} still lists it, so the offer is still out"
                ),
                &dialog,
            ));
        }
        Err(error) => {
            return Err(pressed(
                format!("reading the transfer menu back failed: {}", error.message),
                &dialog,
            ));
        }
    }
    Ok(json!({
        "player": shown_name,
        "entry": label,
        "offer_out": false,
        "withdrawn": true,
        "dialog_title": dialog.0,
        "dialog_message": dialog.1,
        "dialog_confirmed": dialog.2,
        "next_step": "Check the remaining offers with game_transfer_activity_read.",
    }))
}

/// The folder's entry named one of `wanted` (in order of preference), if the folder lists one.
fn entry_named<'a, S: AsRef<str>>(
    folder: &'a Level,
    wanted: &[S],
) -> Option<&'a (String, Element)> {
    wanted.iter().find_map(|want| {
        folder
            .entries
            .iter()
            .find(|(label, _)| labels::is_label(label, &[want.as_ref()]))
    })
}

/// Whether `player`'s transfer menu lists the recall entry enabled, read afresh up to
/// [`READ_BACK_TRIES`] times until it is not. The menu is closed after each read.
fn still_recallable(player: &str, wanted: &[String]) -> Result<bool, ToolError> {
    for _ in 0..READ_BACK_TRIES {
        if menu()?.is_some() {
            close_menu()?;
        }
        let shown_name = open_player(player)?;
        let folder = open_transfer_folder(&shown_name)?;
        close_menu()?;
        if !entry_named(&folder, wanted).is_some_and(|(_, entry)| entry.enabled) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Which side of a loan `game_loan_recall` is ending: a player out on loan (`loan_out`,
/// "Retornar do Empréstimo" / "Recall From Loan") or a player loaned in (`loan_in`,
/// "Terminar Empréstimo" / "Terminate Loan").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LoanDirection {
    Out,
    In,
}

impl LoanDirection {
    fn key(self) -> &'static str {
        match self {
            Self::Out => "loan_out",
            Self::In => "loan_in",
        }
    }
}

/// Resolve candidate labels and optional live `LoanDirection` from `PersonRecallPlayerFromLoan`
/// in `ui_bindings(subtabs: true)`, falling back to static PT/EN labels for both recall and
/// terminate-loan entries.
fn resolve_loan_end_candidates() -> Result<(Vec<String>, Option<LoanDirection>), ToolError> {
    let mut labels = Vec::with_capacity(RECALL_ENTRY.len() + TERMINATE_LOAN_ENTRY.len() + 1);
    let mut live_direction = None;
    if let Some(item) = ui::subtab_action_item(RECALL_ACTION_ID)? {
        if let Some(text) = item
            .get("Text")
            .and_then(Value::as_str)
            .map(ui::strip_markup)
        {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                labels.push(trimmed.to_string());
            }
        }
        if let Some(is_recall) = item
            .get("ActionData")
            .and_then(|data| data.get(LOAN_RECALL_FLAG))
            .and_then(Value::as_bool)
        {
            live_direction = Some(if is_recall {
                LoanDirection::Out
            } else {
                LoanDirection::In
            });
        }
    }
    for &entry in RECALL_ENTRY.iter().chain(TERMINATE_LOAN_ENTRY.iter()) {
        if !labels
            .iter()
            .any(|seen| labels::norm(seen) == labels::norm(entry))
        {
            labels.push(entry.to_string());
        }
    }
    Ok((labels, live_direction))
}

/// Find a loan-end entry (recall for a player loaned out, or terminate for a player loaned in) in
/// the transfer folder, determining `LoanDirection` from the live `ActionData["0x7265636c"]` flag
/// first and falling back to the matched label when unavailable.
fn find_loan_end_entry(
    folder: &Level,
    wanted: &[String],
    live_direction: Option<LoanDirection>,
) -> Option<(LoanDirection, (String, Element))> {
    let found = entry_named(folder, wanted)?.clone();
    let direction = live_direction.unwrap_or_else(|| {
        if labels::is_label(&found.0, &TERMINATE_LOAN_ENTRY) {
            LoanDirection::In
        } else {
            LoanDirection::Out
        }
    });
    Some((direction, found))
}

/// The `game_loan_recall` tool: end the loan of a player the club has out on loan
/// ("Retornar do Empréstimo" / "Recall From Loan") or loaned in ("Terminar Empréstimo" /
/// "Terminate Loan"), through his report's transfer menu. `confirm: false` (the default) only
/// checks the loan can be ended, pressing nothing; `confirm: true` runs the entry, accepts the
/// game's question, acknowledges any notice, and reads the menu again until the entry is no longer
/// enabled.
pub fn loan_recall(arguments: &Value) -> ToolResult {
    let name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "name is required",
                "Pass the player's name, for example from save_youth_and_loans_list (loaned_out or loaned_in).",
            )
        })?;
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let shown_name = open_player(name)?;
    let (wanted, live_direction) = resolve_loan_end_candidates()?;
    let folder = open_transfer_folder(&shown_name)?;
    let Some((direction, (label, entry))) = find_loan_end_entry(&folder, &wanted, live_direction)
    else {
        let offered = folder.labels();
        close_menu()?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the transfer menu of {shown_name} lists no recall or terminate-loan entry it recognises, so he is not on loan or the entry reads in another language"
            ),
            "Check loaned_out and loaned_in players with save_youth_and_loans_list; the entry is matched by its ActionID or Portuguese/English label.",
        )
        .with_details(json!({ "offered": offered })));
    };
    if !entry.enabled {
        close_menu()?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{label:?} is listed for {shown_name} but disabled"),
            "His loan cannot be ended now: it has no recall/termination option, the transfer window is closed, the recall date has not come, or the loan was already ended.",
        ));
    }
    if !confirm {
        close_menu()?;
        let note = match direction {
            LoanDirection::Out => {
                "Dry run: he is out on loan and can be recalled. Call again with apply: true to end the loan."
            }
            LoanDirection::In => {
                "Dry run: he is loaned in and his loan can be terminated. Call again with apply: true to end the loan."
            }
        };
        return Ok(json!({
            "player": shown_name,
            "direction": direction.key(),
            "entry": label,
            "recallable": true,
            "recalled": false,
            "note": note,
        }));
    }
    let via = press(&entry)?["via"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if via != RUN_VIA {
        close_menu()?;
        return Err(not_confirmed(
            RECALL_STEP,
            format!("pressing {label:?} went through {via:?}, which does not run an action"),
        ));
    }
    // From here the entry was run: every failure says so, with what the game showed.
    let pressed = |message: String, question: &Dialog, notice: &Dialog| {
        ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            message,
            "The entry was pressed. Read his transfer menu (game_player_action) before trying again: an ended loan's entry is disabled or gone.",
        )
        .with_details(json!({
            "step": RECALL_STEP,
            "direction": direction.key(),
            "pressed": label,
            "question": dialog_value(question),
            "notice": dialog_value(notice),
        }))
    };
    let none: Dialog = (None, None, false);
    // The question ("Fazer Retornar …?" / "Terminar empréstimo de …?") is answered; on a recall
    // the game may at once replace it with a notice ("Anulação de empréstimo"), so the dialog
    // panel never reads as closed in between.
    let question = wait_for_modal_and_handle(true).map_err(|error| {
        pressed(
            format!("answering the game's question failed: {}", error.message),
            &none,
            &none,
        )
    })?;
    if question.0.is_none() {
        return Err(pressed(
            "the game asked nothing after the entry".into(),
            &question,
            &none,
        ));
    }
    let notice = wait_for_modal_and_handle(true).map_err(|error| {
        pressed(
            format!("acknowledging the game's notice failed: {}", error.message),
            &question,
            &none,
        )
    })?;
    if notice.0.is_some() && !notice.2 {
        return Err(pressed(
            "the game's notice did not close after it was acknowledged".into(),
            &question,
            &notice,
        ));
    }
    // Use the caller's full `name` (not the abbreviated `shown_name` like "L. Foster") so
    // global search still finds him if terminating a loan-in closed the report and sent him back.
    match still_recallable(name, &wanted) {
        Ok(false) => {}
        Ok(true) => {
            return Err(pressed(
                format!(
                    "after {label:?} the transfer menu of {shown_name} still offers it, so the loan was not ended"
                ),
                &question,
                &notice,
            ));
        }
        Err(error) => {
            return Err(pressed(
                format!("reading the transfer menu back failed: {}", error.message),
                &question,
                &notice,
            ));
        }
    }
    let next_step = match direction {
        LoanDirection::Out => {
            "He returns to the club over the next days (game_advance); his report then lists no recall entry and the squad holds him."
        }
        LoanDirection::In => {
            "His loan has been terminated and he returns to his parent club; save_youth_and_loans_list (loaned_in) drops him once saved."
        }
    };
    Ok(json!({
        "player": shown_name,
        "direction": direction.key(),
        "entry": label,
        "recallable": false,
        "recalled": true,
        "question": dialog_value(&question),
        "notice": dialog_value(&notice),
        "next_step": next_step,
    }))
}

/// The contract folder's entry that releases a player at once on a free ("Release On A Free"),
/// paying up his contract.
pub(crate) const RELEASE_FREE_ENTRY: [&str; 2] = ["Dispensar", "Release On A Free"];
const RELEASE_FREE_ACTION_ID: &str = "PersonReleaseClubFreeTransfer";
/// The contract folder's entry that ends his contract by mutual agreement.
pub(crate) const MUTUAL_TERMINATION_ENTRY: [&str; 2] =
    ["Dispensar por mútuo acordo", "Mutual Termination"];
const MUTUAL_TERMINATION_ACTION_ID: &str = "PersonMutualTerminationContract";
const RELEASE_STEP: &str = "release player";

/// How `game_player_release` ends a contract: on a free (the club pays him up) or by mutual
/// agreement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Release {
    Free,
    Mutual,
}

impl Release {
    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().replace(['-', ' '], "_").as_str() {
            "free" | "release_on_a_free" => Some(Self::Free),
            "mutual" | "mutual_termination" => Some(Self::Mutual),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Mutual => "mutual",
        }
    }

    fn action_id(self) -> &'static str {
        match self {
            Self::Free => RELEASE_FREE_ACTION_ID,
            Self::Mutual => MUTUAL_TERMINATION_ACTION_ID,
        }
    }

    fn entry(self) -> &'static [&'static str; 2] {
        match self {
            Self::Free => &RELEASE_FREE_ENTRY,
            Self::Mutual => &MUTUAL_TERMINATION_ENTRY,
        }
    }
}

/// Whether `name`'s contract folder lists any of `wanted`, opened afresh up to [`READ_BACK_TRIES`]
/// times while the answer is not `want`. `None` when his menu has no contract folder (a player
/// who left the club). The menu is closed after each read.
fn release_entry_listed(
    name: &str,
    wanted: &[String],
    want: bool,
) -> Result<Option<bool>, ToolError> {
    let mut read = None;
    for _ in 0..READ_BACK_TRIES {
        if menu()?.is_some() {
            close_menu()?;
        }
        let shown_name = open_player(name)?;
        let top = open_actions(&shown_name)?;
        let folder = top
            .entries
            .iter()
            .find(|(label, _)| labels::is_label(label, &CONTRACT_FOLDER))
            .cloned();
        let Some((_, folder)) = folder else {
            close_menu()?;
            return Ok(None);
        };
        let level = open_folder(0, &folder, &shown_name)?;
        close_menu()?;
        let listed = level.is_some_and(|level| entry_named(&level, wanted).is_some());
        read = Some(listed);
        if listed == want {
            break;
        }
    }
    Ok(read)
}

/// The `game_player_release` tool: end an own player's contract now, through his report's
/// contract folder, on a free ("Release On A Free": the club pays up his contract) or by mutual
/// termination. `confirm: false` (the default) presses the entry, reads the game's question (what
/// it costs) and answers no, then reads the menu back to check the entry is still listed;
/// `confirm: true` answers yes and reads the menu back until the entry or the contract folder is
/// gone. Releasing him at the end of his contract is `game_player_action`.
pub fn player_release(arguments: &Value) -> ToolResult {
    let name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "name is required",
                "Pass the player's name, for example from save_squad_list.",
            )
        })?;
    let how_text = arguments
        .get("how")
        .and_then(Value::as_str)
        .unwrap_or("free");
    let how = Release::parse(how_text).ok_or_else(|| {
        ToolError::invalid(
            format!("unknown release {how_text:?}"),
            "Pass how: free (Release On A Free, the club pays up his contract) or mutual (Mutual Termination).",
        )
    })?;
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if menu()?.is_some() {
        close_menu()?;
    }
    // A question left open would be read as this release's own (live 2026-12-04).
    if open_panels()?.iter().any(|panel| panel == MODAL_DIALOG) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "a game dialog is already open",
            "Answer it first (game_ui_find under GenericModalDialog, then game_ui_press); nothing was pressed.",
        ));
    }
    let shown_name = open_player(name)?;
    let wanted = resolve_action_labels(how.action_id(), how.entry())?;
    let folder = open_named_folder(&shown_name, &CONTRACT_FOLDER)?;
    let Some((label, entry)) = entry_named(&folder, &wanted).cloned() else {
        let offered = folder.labels();
        close_menu()?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the contract folder of {shown_name} lists no {} release entry that this tool recognises",
                how.key()
            ),
            "He may not be the club's player, or the game does not offer this release now (for example outside the transfer window); the entry is matched by its Portuguese or English label.",
        )
        .with_details(json!({ "offered": offered })));
    };
    if !entry.enabled {
        close_menu()?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{label:?} is listed for {shown_name} but disabled"),
            "The game does not let him be released this way now.",
        ));
    }
    let via = press(&entry)?["via"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if via != RUN_VIA {
        close_menu()?;
        return Err(not_confirmed(
            RELEASE_STEP,
            format!("pressing {label:?} went through {via:?}, which does not run an action"),
        ));
    }
    // From here the entry was pressed: every failure says so, with what the game showed.
    let pressed = |message: String, question: Value| {
        ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            message,
            "The entry was pressed. Read his contract folder (game_player_action) and the screen (game_state) before trying again.",
        )
        .with_details(json!({ "step": RELEASE_STEP, "pressed": label, "question": question }))
    };
    let before = open_panels().unwrap_or_default();
    let modal = wait_for_modal().map_err(|error| {
        pressed(
            format!("reading the game's question failed: {}", error.message),
            Value::Null,
        )
    })?;
    let Some(modal) = modal else {
        let opened: Vec<String> = open_panels()
            .unwrap_or_default()
            .into_iter()
            .filter(|panel| !before.contains(panel))
            .collect();
        return Err(pressed(
            format!("the game asked nothing after the entry; panels opened: {opened:?}"),
            Value::Null,
        ));
    };
    let asked = json!({ "title": modal.title, "message": modal.message });
    let about_him = [modal.title.as_deref(), modal.message.as_deref()]
        .into_iter()
        .flatten()
        .any(|text| names_player(text, &shown_name));
    // A question about someone else is never accepted.
    let accept = confirm && about_him;
    let answer = |modal: &Modal| {
        answer_modal(modal, accept).map_err(|error| {
            pressed(
                format!("answering the game's question failed: {}", error.message),
                asked.clone(),
            )
        })
    };
    let mut closed = answer(&modal)?;
    if !closed {
        // Live 2026-12-04 the first answer, pressed as the question appeared, left it open; the
        // same answer pressed again closed it. Only the same question is answered again.
        if let Some(again) = wait_for_modal().ok().flatten()
            && again.title == modal.title
            && again.message == modal.message
        {
            closed = answer(&again)?;
        }
    }
    let question = json!({
        "title": modal.title,
        "message": modal.message,
        "answered": if accept { "yes" } else { "no" },
        "closed": closed,
    });
    if !closed {
        return Err(pressed(
            "the game's question did not close after it was answered".into(),
            question,
        ));
    }
    if confirm && !about_him {
        return Err(pressed(
            format!("the game's question does not name {shown_name}, so it was answered no"),
            question,
        ));
    }
    // A notice may follow the answer; acknowledge it so the next call finds the screen free.
    let notice = if accept {
        wait_for_modal_and_handle(true).map_err(|error| {
            pressed(
                format!("acknowledging the game's notice failed: {}", error.message),
                question.clone(),
            )
        })?
    } else {
        (None, None, false)
    };
    // A release on a free ends the contract at once, so the entry goes. Mutual termination only
    // offers it to the player, who answers later, so the entry may stay.
    let want_listed = !confirm;
    let listed = release_entry_listed(&shown_name, &wanted, want_listed).map_err(|error| {
        pressed(
            format!("reading the menu back failed: {}", error.message),
            question.clone(),
        )
    })?;
    let checked = !confirm || how == Release::Free;
    if checked && listed.unwrap_or(false) != want_listed {
        let message = if confirm {
            format!(
                "after the question was answered yes, the contract folder of {shown_name} still lists {label:?}"
            )
        } else {
            format!(
                "after the question was answered no, the contract folder of {shown_name} no longer lists {label:?}"
            )
        };
        return Err(pressed(message, question));
    }
    Ok(json!({
        "player": shown_name,
        "how": how.key(),
        "entry": label,
        "question": question,
        "notice": dialog_value(&notice),
        "released": confirm,
        "entry_listed": listed,
        "next_step": if confirm && how == Release::Free {
            "He is no longer under contract with the club; save_squad_list shows it once the career is saved."
        } else if confirm {
            "The termination was offered to him; he answers later, in the inbox. Until then his contract stands."
        } else {
            "Nothing was done: the question was answered no and the entry is still listed. Call again with apply: true to release him."
        },
    }))
}

/// A dialog the game showed: its title, its message, and whether it closed once answered.
type Dialog = (Option<String>, Option<String>, bool);

fn dialog_value(dialog: &Dialog) -> Value {
    match dialog {
        (None, None, _) => Value::Null,
        (title, message, closed) => json!({ "title": title, "message": message, "closed": closed }),
    }
}

/// Open the offer card that offers `name` to other clubs, through his transfer folder. Returns
/// the name the report shows and the entry pressed. A missing or disabled entry is a refusal,
/// with the entries the folder offered.
pub(crate) fn open_offer_to_clubs(name: &str) -> Result<(String, String), ToolError> {
    let shown_name = open_player(name)?;
    let wanted = resolve_action_labels(OFFER_TO_CLUBS_ACTION_ID, &OFFER_TO_CLUBS_ENTRY)?;
    let folder = open_transfer_folder(&shown_name)?;
    let Some((label, entry)) = entry_named(&folder, &wanted).cloned() else {
        let offered = folder.labels();
        close_menu()?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the transfer menu of {shown_name} lists no entry offering him to clubs that this tool recognises"
            ),
            "The entry is gone while an earlier offer of him awaits the clubs' answers (they come in the inbox within days), and is matched by its Portuguese or English label.",
        )
        .with_details(json!({ "offered": offered })));
    };
    if !entry.enabled {
        close_menu()?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{label:?} is listed for {shown_name} but disabled"),
            "The game does not let him be offered to clubs now.",
        ));
    }
    let via = press(&entry)?["via"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if via != RUN_VIA {
        close_menu()?;
        return Err(not_confirmed(
            OFFER_TO_CLUBS_STEP,
            format!("pressing {label:?} went through {via:?}, which does not run an action"),
        ));
    }
    Ok((shown_name, label))
}

/// Whether `player`'s transfer menu still lists the entry offering him to clubs, read afresh up
/// to [`READ_BACK_TRIES`] times until it is gone. The menu is closed after each read.
pub(crate) fn offer_to_clubs_listed(player: &str) -> Result<bool, ToolError> {
    for _ in 0..READ_BACK_TRIES {
        if menu()?.is_some() {
            close_menu()?;
        }
        let shown_name = open_player(player)?;
        let wanted = resolve_action_labels(OFFER_TO_CLUBS_ACTION_ID, &OFFER_TO_CLUBS_ENTRY)?;
        let folder = open_transfer_folder(&shown_name)?;
        close_menu()?;
        if entry_named(&folder, &wanted).is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A clause the club can act on from a player's actions menu.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Clause {
    /// An own player's contract extension at the club's option.
    ContractExtension,
    /// The buy-back clause of a player the club sold.
    BuyBack,
}

impl Clause {
    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().replace(['-', ' '], "_").as_str() {
            "contract_extension" | "extension" => Some(Self::ContractExtension),
            "buy_back" | "buyback" => Some(Self::BuyBack),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::ContractExtension => "contract_extension",
            Self::BuyBack => "buy_back",
        }
    }

    fn folder(self) -> &'static [&'static str] {
        match self {
            Self::ContractExtension => &CONTRACT_FOLDER,
            Self::BuyBack => &TRANSFER_FOLDER,
        }
    }

    fn action_id(self) -> &'static str {
        match self {
            Self::ContractExtension => EXTENSION_ACTION_ID,
            Self::BuyBack => BUY_BACK_ACTION_ID,
        }
    }

    fn entry(self) -> &'static [&'static str; 2] {
        match self {
            Self::ContractExtension => &EXTENSION_ENTRY,
            Self::BuyBack => &BUY_BACK_ENTRY,
        }
    }
}

/// Open `player`'s menu and its folder labelled one of `labels`, and return the folder. The menu
/// is left open on success and closed on error.
fn open_named_folder(player: &str, labels: &[&str]) -> Result<Level, ToolError> {
    let top = open_actions(player)?;
    let Some((folder_label, folder)) = top
        .entries
        .iter()
        .find(|(label, _)| labels::is_label(label, labels))
    else {
        let offered = top.labels();
        close_menu()?;
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!("the actions menu of {player} has no {:?} folder", labels[0]),
            "Read the menu with game_player_action to see what it offers.",
        )
        .with_details(json!({ "offered": offered })));
    };
    let Some(level) = open_folder(0, folder, player)? else {
        close_menu()?;
        return Err(not_confirmed(
            CLAUSE_STEP,
            format!("hovering {folder_label:?} in {player}'s menu opened nothing"),
        ));
    };
    Ok(level)
}

/// Open `name`'s report the way `clause` needs (from the transfer clauses card for a buy-back),
/// resolve the clause's labels via `ui_bindings`, and open the folder holding its entry. Returns
/// the name the report shows, the folder (menu open), and the resolved candidate labels.
fn open_clause_folder(
    name: &str,
    clause: Clause,
) -> Result<(String, Level, Vec<String>), ToolError> {
    if menu()?.is_some() {
        close_menu()?;
    }
    if clause == Clause::BuyBack {
        open_transfer_clauses_card()?;
    }
    let shown_name = open_player(name)?;
    let wanted = resolve_action_labels(clause.action_id(), clause.entry())?;
    let folder = open_named_folder(&shown_name, clause.folder())?;
    Ok((shown_name, folder, wanted))
}

/// Whether `message` names the player the report shows as `shown_name`: it holds his last name.
fn names_player(message: &str, shown_name: &str) -> bool {
    let Some(last) = shown_name.split_whitespace().last() else {
        return false;
    };
    let last = last.to_lowercase();
    message
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'')
        .any(|word| word == last)
}

/// Whether `name`'s folder lists `clause`'s entry, opened afresh up to [`READ_BACK_TRIES`] times
/// while the answer is not `want`. For a buy-back also whether the withdraw entry is listed. The
/// menu is closed after each read.
fn clause_entry_listed(
    name: &str,
    clause: Clause,
    wanted: &[String],
    want: bool,
) -> Result<(bool, bool), ToolError> {
    let mut read = (!want, false);
    for _ in 0..READ_BACK_TRIES {
        if menu()?.is_some() {
            close_menu()?;
        }
        if clause == Clause::BuyBack {
            open_transfer_clauses_card()?;
        }
        let shown_name = open_player(name)?;
        let withdraw_wanted = if clause == Clause::BuyBack {
            resolve_action_labels(WITHDRAW_ACTION_ID, &WITHDRAW_ENTRY)?
        } else {
            Vec::new()
        };
        let folder = open_named_folder(&shown_name, clause.folder())?;
        close_menu()?;
        read = (
            entry_named(&folder, wanted).is_some(),
            clause == Clause::BuyBack && entry_named(&folder, &withdraw_wanted).is_some(),
        );
        if read.0 == want {
            break;
        }
    }
    Ok(read)
}

/// The `game_clause_activate` tool: act on a clause from a player's actions menu, the extension
/// clause of an own player's contract or the buy-back clause of a player the club sold.
/// `confirm: false` (the default) presses the entry, reads the game's question (the years or the
/// price) and answers no, then reads the menu back to check the entry is still listed;
/// `confirm: true` answers yes and reads the menu back until the entry is gone.
pub fn clause_activate(arguments: &Value) -> ToolResult {
    let name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "name is required",
                "Pass the player's name, for example from game_transfer_clauses_read or save_squad_list.",
            )
        })?;
    let clause = arguments
        .get("clause")
        .and_then(Value::as_str)
        .and_then(Clause::parse)
        .ok_or_else(|| {
            ToolError::invalid(
                "clause must be contract_extension or buy_back",
                "Pass contract_extension for an own player's contract extension clause, or buy_back for a player the club sold with a buy-back clause.",
            )
        })?;
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let (shown_name, folder, wanted) = open_clause_folder(name, clause)?;
    let Some((label, entry)) = entry_named(&folder, &wanted).cloned() else {
        let offered = folder.labels();
        close_menu()?;
        let why = match clause {
            Clause::ContractExtension => {
                "His contract holds no extension clause the club can trigger now, or it was already triggered; the entry is matched by its Portuguese or English label."
            }
            Clause::BuyBack => {
                "The club holds no buy-back clause on him that can be used now (game_transfer_clauses_read lists the clauses), or an offer for him is already out; the entry is matched by its Portuguese or English label."
            }
        };
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the menu of {shown_name} lists no {} entry that this tool recognises",
                clause.key()
            ),
            why,
        )
        .with_details(json!({ "offered": offered })));
    };
    if !entry.enabled {
        close_menu()?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{label:?} is listed for {shown_name} but disabled"),
            "The game does not let the clause be used now.",
        ));
    }
    let via = press(&entry)?["via"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if via != RUN_VIA {
        close_menu()?;
        return Err(not_confirmed(
            CLAUSE_STEP,
            format!("pressing {label:?} went through {via:?}, which does not run an action"),
        ));
    }
    // From here the entry was pressed: every failure says so, with what the game showed.
    let pressed = |message: String, question: Value| {
        ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            message,
            "The entry was pressed. Read the player's menu (game_player_action) and, for a buy-back, game_transfer_activity_read before trying again.",
        )
        .with_details(json!({ "step": CLAUSE_STEP, "pressed": label, "question": question }))
    };
    let modal = wait_for_modal().map_err(|error| {
        pressed(
            format!("reading the game's question failed: {}", error.message),
            Value::Null,
        )
    })?;
    let Some(modal) = modal else {
        return Err(pressed(
            "the game asked nothing after the entry".into(),
            Value::Null,
        ));
    };
    let asked = json!({ "title": modal.title, "message": modal.message });
    let about_him = modal
        .message
        .as_deref()
        .is_some_and(|message| names_player(message, &shown_name));
    // A question about someone else is never accepted.
    let accept = confirm && about_him;
    let closed = answer_modal(&modal, accept).map_err(|error| {
        pressed(
            format!("answering the game's question failed: {}", error.message),
            asked.clone(),
        )
    })?;
    let question = json!({
        "title": modal.title,
        "message": modal.message,
        "answered": if accept { "yes" } else { "no" },
        "closed": closed,
    });
    if !closed {
        return Err(pressed(
            "the game's question did not close after it was answered".into(),
            question,
        ));
    }
    if !about_him {
        return Err(pressed(
            format!("the game's question does not name {shown_name}, so it was answered no"),
            question,
        ));
    }
    let want_listed = !confirm;
    let (listed, offer_out) = clause_entry_listed(&shown_name, clause, &wanted, want_listed)
        .map_err(|error| {
            pressed(
                format!("reading the menu back failed: {}", error.message),
                question.clone(),
            )
        })?;
    if listed != want_listed {
        let message = if confirm {
            format!(
                "after the question was answered yes, the menu of {shown_name} still lists {label:?}"
            )
        } else {
            format!(
                "after the question was answered no, the menu of {shown_name} no longer lists {label:?}"
            )
        };
        return Err(pressed(message, question));
    }
    if clause == Clause::BuyBack && confirm && !offer_out {
        return Err(pressed(
            format!(
                "after the buy-back the transfer menu of {shown_name} lists no offer to withdraw"
            ),
            question,
        ));
    }
    let next_step = match (clause, confirm) {
        (_, false) => {
            "Nothing was done: the question was answered no and the entry is still listed. Call again with apply: true to use the clause."
        }
        (Clause::ContractExtension, true) => {
            "His contract now runs on by the years the question named; save_squad_list reads contract_end once the career is saved."
        }
        (Clause::BuyBack, true) => {
            "The offer is out: game_transfer_activity_read lists it and game_transfer_offer_withdraw takes it back. The club answers in the inbox."
        }
    };
    Ok(json!({
        "player": shown_name,
        "clause": clause.key(),
        "entry": label,
        "question": question,
        "activated": confirm,
        "entry_listed": listed,
        "offer_out": (clause == Clause::BuyBack).then_some(offer_out),
        "next_step": next_step,
    }))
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
    fn a_release_is_free_or_mutual_and_finds_only_its_own_entry() {
        assert!(matches!(Release::parse("free"), Some(Release::Free)));
        assert!(matches!(
            Release::parse("Release On A Free"),
            Some(Release::Free)
        ));
        assert!(matches!(Release::parse(" Mutual "), Some(Release::Mutual)));
        assert!(matches!(
            Release::parse("mutual-termination"),
            Some(Release::Mutual)
        ));
        assert!(Release::parse("loan").is_none());
        // "Dispensar no final do contracto" starts with the free release's label but is another
        // entry: only the exact label counts.
        let folder = contract();
        assert_eq!(
            entry_named(&folder, Release::Free.entry()).map(|(found, _)| found.as_str()),
            Some("Dispensar")
        );
        assert!(entry_named(&folder, Release::Mutual.entry()).is_none());
        let english = Level {
            entries: vec![
                entry("Release On A Free"),
                entry("Mutual Termination"),
                entry("Enter Contract Negotiations"),
            ],
        };
        assert_eq!(
            entry_named(&english, Release::Mutual.entry()).map(|(found, _)| found.as_str()),
            Some("Mutual Termination")
        );
    }

    #[test]
    fn a_release_checks_its_arguments_before_the_game() {
        let no_name = player_release(&json!({ "how": "free" })).unwrap_err();
        assert_eq!(no_name.code, Code::InvalidArgument);
        let bad_how = player_release(&json!({ "name": "Zé Lucas", "how": "loan" })).unwrap_err();
        assert_eq!(bad_how.code, Code::InvalidArgument);
    }

    #[test]
    fn the_recall_entry_is_found_by_its_label_in_either_language() {
        let wanted: Vec<String> = RECALL_ENTRY
            .iter()
            .chain(TERMINATE_LOAN_ENTRY.iter())
            .map(|s| s.to_string())
            .collect();
        for label in ["Retornar do Empréstimo", "Recall From Loan"] {
            let folder = Level {
                entries: vec![entry("Empréstimo"), entry(label), entry("Ver cláusulas")],
            };
            let (dir, (found, _)) = find_loan_end_entry(&folder, &wanted, None).unwrap();
            assert_eq!(dir, LoanDirection::Out);
            assert_eq!(found, label);
        }
        for label in ["Terminar Empréstimo", "Terminate Loan"] {
            let folder = Level {
                entries: vec![
                    entry("Declarar Interesse"),
                    entry(label),
                    entry("Adicionar como Alvo de Transferência"),
                ],
            };
            let (dir, (found, _)) = find_loan_end_entry(&folder, &wanted, None).unwrap();
            assert_eq!(dir, LoanDirection::In);
            assert_eq!(found, label);
        }
        // Live ActionData direction overrides label matching in third languages.
        let german = Level {
            entries: vec![entry("Leihe beenden")],
        };
        let german_wanted = vec!["Leihe beenden".to_string()];
        let (dir, (found, _)) =
            find_loan_end_entry(&german, &german_wanted, Some(LoanDirection::In)).unwrap();
        assert_eq!(dir, LoanDirection::In);
        assert_eq!(found, "Leihe beenden");

        let folder = Level {
            entries: vec![entry("Empréstimo"), entry("Oferecer via TransferRoom")],
        };
        assert!(find_loan_end_entry(&folder, &wanted, None).is_none());
    }

    #[test]
    fn resolve_loan_end_candidates_reads_recl_flag_for_loan_in_and_loan_out() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        for (recl, expected_dir, label) in [
            (false, LoanDirection::In, "Leihe beenden"),
            (true, LoanDirection::Out, "Aus Leihe zurückholen"),
        ] {
            let text = label.to_string();
            let server = ScriptedServer::start(move |line| {
                json!({
                    "id": id_of(line),
                    "ok": true,
                    "result": {
                        "items": [],
                        "subtabs": [{
                            "action": "PersonRecallPlayerFromLoan",
                            "is_valid": true,
                            "items": [{
                                "Text": text,
                                "ActionData": { "0x7265636c": recl }
                            }]
                        }]
                    }
                })
                .to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let (wanted, dir) = resolve_loan_end_candidates().unwrap();
            assert_eq!(dir, Some(expected_dir));
            assert_eq!(wanted[0], label);
        }
    }

    #[test]
    fn a_clause_is_named_either_way_and_finds_its_entry_in_either_language() {
        assert_eq!(
            Clause::parse("contract_extension"),
            Some(Clause::ContractExtension)
        );
        assert_eq!(Clause::parse("Buy-Back"), Some(Clause::BuyBack));
        assert_eq!(Clause::parse("release"), None);
        for label in ["Fazer Proposta de Recompra", "Make Buy Back Offer"] {
            let folder = Level {
                entries: vec![entry("Declarar Interesse"), entry(label)],
            };
            assert!(entry_named(&folder, Clause::BuyBack.entry()).is_some());
            assert!(entry_named(&folder, Clause::ContractExtension.entry()).is_none());
        }
        for label in [
            "Activar Cláusula de Prolongamento do Contrato",
            "Trigger Contract Extension Clause",
        ] {
            let folder = Level {
                entries: vec![entry("Dispensar"), entry(label)],
            };
            assert!(entry_named(&folder, Clause::ContractExtension.entry()).is_some());
        }
    }

    #[test]
    fn the_question_must_name_the_player_by_his_last_name() {
        assert!(names_player(
            "Activar cláusula de prolongamento do contrato por 1 ano(s) para Prince Cissé?",
            "P. Cissé"
        ));
        assert!(names_player(
            "Are you sure you want to buy André Gomes back from Casa Pia for €2.5M?",
            "André Gomes"
        ));
        assert!(!names_player(
            "Trigger 1 year contract extension clause for Prince Cissé?",
            "A. Silva"
        ));
        assert!(!names_player("Cisséa?", "P. Cissé"));
    }

    #[test]
    fn a_dialog_that_never_showed_is_null() {
        assert_eq!(dialog_value(&(None, None, false)), Value::Null);
        assert_eq!(
            dialog_value(&(Some("Anulação de empréstimo".into()), None, true)),
            json!({"title": "Anulação de empréstimo", "message": null, "closed": true})
        );
    }

    #[test]
    fn the_withdraw_entry_is_found_by_its_label_in_either_language() {
        let portuguese = Level {
            entries: vec![
                entry("Fazer Proposta de Transferência"),
                entry(" cancelar proposta de  Transferência "),
            ],
        };
        let (label, _) = withdraw_entry(&portuguese).unwrap();
        assert_eq!(label, " cancelar proposta de  Transferência ");
        let english = Level {
            entries: vec![
                entry("Make Transfer Offer"),
                entry("Withdraw Transfer Offer"),
            ],
        };
        assert_eq!(
            withdraw_entry(&english).unwrap().0,
            "Withdraw Transfer Offer"
        );
        let none_out = Level {
            entries: vec![entry("Fazer Proposta de Transferência"), entry("Cancelar")],
        };
        assert!(withdraw_entry(&none_out).is_none());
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

    #[test]
    fn resolve_action_labels_prefers_live_third_language_and_deduplicates() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        let server = ScriptedServer::start(|line| {
            let request: Value = serde_json::from_str(line).unwrap();
            assert_eq!(request["op"], "ui_bindings");
            assert_eq!(request["subtabs"], true);
            json!({
                "id": id_of(line),
                "ok": true,
                "result": {
                    "items": [],
                    "subtabs": [
                        {
                            "action": "PersonWithdrawPlayerTransferOffer",
                            "is_valid": true,
                            "items": [{"Text": "Retirer l'offre de transfert"}]
                        },
                        {
                            "action": "PersonMutualTerminationContract",
                            "is_valid": true,
                            "items": [{"Text": "  mutual termination  "}]
                        }
                    ]
                }
            })
            .to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // French label prepended ahead of PT/EN fallbacks and matches a French menu folder.
        let withdraw = resolve_action_labels(WITHDRAW_ACTION_ID, &WITHDRAW_ENTRY).unwrap();
        assert_eq!(
            withdraw,
            vec![
                "Retirer l'offre de transfert",
                "Cancelar Proposta de Transferência",
                "Withdraw Transfer Offer",
            ]
        );
        let french_folder = Level {
            entries: vec![
                entry("Faire une offre de transfert"),
                entry("Retirer l'offre de transfert"),
            ],
        };
        assert_eq!(
            entry_named(&french_folder, &withdraw).map(|(label, _)| label.as_str()),
            Some("Retirer l'offre de transfert")
        );

        // Case-insensitive deduplication when the live label already exists in fallbacks.
        let mutual =
            resolve_action_labels(MUTUAL_TERMINATION_ACTION_ID, &MUTUAL_TERMINATION_ENTRY).unwrap();
        assert_eq!(
            mutual,
            vec!["mutual termination", "Dispensar por mútuo acordo"]
        );

        // Missing action in subtabs falls back cleanly to static entries.
        let recall = resolve_action_labels(RECALL_ACTION_ID, &RECALL_ENTRY).unwrap();
        assert_eq!(recall, vec!["Retornar do Empréstimo", "Recall From Loan"]);
    }

    #[test]
    fn resolve_action_labels_falls_back_when_ui_bindings_unsupported() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        let server = ScriptedServer::start(|line| {
            json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        let labels =
            resolve_action_labels(OFFER_TO_CLUBS_ACTION_ID, &OFFER_TO_CLUBS_ENTRY).unwrap();
        assert_eq!(
            labels,
            vec!["Oferecer via TransferRoom", "Offer via TransferRoom"]
        );
    }

    #[test]
    fn an_action_dialog_followed_by_a_notice_is_closed() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, _stage) = crate::game::club::tests::question_then_notice_server(false);
        let _env = BridgeEnv::set(server.addr());
        let (title, _, closed, followup) = answer_action_dialog().unwrap();
        assert_eq!(title.as_deref(), Some("Período de Experiência"));
        assert!(closed);
        let followup = followup.unwrap();
        assert_eq!(followup["title"], json!("Teste Proposto"));
        assert_eq!(followup["closed"], json!(true));
    }

    #[test]
    fn an_action_dialog_followed_by_a_question_is_left_open_unconfirmed() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, stage) = crate::game::club::tests::question_then_notice_server(true);
        let _env = BridgeEnv::set(server.addr());
        let (_, _, closed, followup) = answer_action_dialog().unwrap();
        assert!(!closed);
        let followup = followup.unwrap();
        assert_eq!(followup["closed"], json!(false));
        assert_eq!(
            followup["message"],
            json!("Luuk de Jong pede alojamento pago pelo clube. Aceitar?")
        );
        assert_eq!(
            *stage.lock().unwrap(),
            1,
            "the follow-up question was not answered"
        );
    }
}
