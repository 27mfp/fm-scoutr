//! The transfer status of the club's own players: the player report's "Situação de transferência"
//! page (`TransferStatus`), where a player is put on the transfer list or the loan list and given an
//! asking price, and where the clubs interested in him are counted.

use serde_json::{Value, json};

use super::*;

const STATUS_PANEL: &str = "TransferStatus";
const STATUS_NAV: &str = "NavEntry";
const TRANSFER_DROPDOWN: &str = "SetTransferStatusDropdown";
const LOAN_DROPDOWN: &str = "SetLoanStatusDropdown";
const TRANSFER_STATUS_TAB: &str = "transfer-status-tab";
const LOAN_STATUS_TAB: &str = "loan-status-tab";
const SELECTION: &str = "SelectionField";
const ASKING_PRICE: &str = "AskingPrice";
const STATUS_CONFIRM: &str = "ConfirmButton";
const STATUS_ACTIONS: &str = "StatusAndLoanActions";
const SUMMARY: &str = "LeftFrame";
const MENU_ROOT: &str = "floating-element-root";
/// The interested-clubs tabs, by the name of their button.
const INTEREST: [(&str, &str); 3] = [
    ("offers", "Offers"),
    ("active", "ActiveInterests"),
    ("rumoured", "RumouredInterests"),
];
/// Reads after the confirm press while a confirmation dialog may open.
const CONFIRM_TRIES: u32 = 10;

/// The count in a tab title such as "Propostas (2)".
pub(crate) fn title_count(title: &str) -> Option<u32> {
    let (_, rest) = title.rsplit_once('(')?;
    rest.strip_suffix(')')?.trim().parse().ok()
}

/// The transfer status page's reading: the summary tiles, the interested clubs and what the
/// transfer and loan dropdowns and the asking price are set to.
pub(crate) fn parse_transfer_status(texts: &[Element]) -> Value {
    let summary = |tile: &str, name: &str| {
        texts
            .iter()
            .filter(|text| text.under(SUMMARY) && text.under(tile) && named(text, name))
            .find_map(plain)
    };
    let selected = |dropdown: &str| {
        texts
            .iter()
            .filter(|text| text.under(dropdown) && text.under(SELECTION))
            .find_map(plain)
    };
    let mut interest = serde_json::Map::new();
    for (key, button) in INTEREST {
        let count = texts
            .iter()
            .filter(|text| text.under(button) && named(text, "Title"))
            .find_map(plain)
            .and_then(|title| title_count(&title));
        interest.insert(key.into(), json!(count));
    }
    let asking = texts
        .iter()
        .filter(|text| text.under(ASKING_PRICE) && text.under("combobox") && text.name.is_none())
        .find_map(plain);
    json!({
        "transfer_value": summary("TransferValue", "value"),
        "transfer_status": selected(TRANSFER_DROPDOWN),
        "loan_status": selected(LOAN_DROPDOWN),
        "transfer_tile": summary("TransferStatus", "text"),
        "loan_tile": summary("LoanStatus", "text"),
        "asking_price": asking.as_deref().map(|shown| json!({
            "shows": shown,
            "euros": parse_money(shown),
        })),
        "interest": interest,
    })
}

/// The open status page's root, when it is visibly in front and shows `name`'s status.
fn status_root(name: &str) -> Result<Option<String>, ToolError> {
    if !panel_open(STATUS_PANEL)? {
        return Ok(None);
    }
    let shows = shown(json!({ "name": TITLE_PLAYER_NAME }))?
        .iter()
        .find_map(plain)
        .is_some_and(|shown_name| same_player(&shown_name, name));
    if !shows {
        return Ok(None);
    }
    let Some(panel) = find(json!({ "name": STATUS_PANEL, "type": "Panel" }))?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    if !panel.shown {
        return Ok(None);
    }
    let in_front = !shown(json!({ "name": TRANSFER_STATUS_TAB, "under": panel.path }))?.is_empty()
        || !shown(json!({ "name": SUMMARY, "under": panel.path }))?.is_empty();
    Ok(in_front.then_some(panel.path))
}

/// Open `name`'s transfer status page (`TransferStatus`) via `SelectSubtabEvent` on `PlayerReport`
/// first (ADR 0012, item 1), falling back to the report's transfer menu (`NavEntry`) on an older
/// bridge or if the event did not bring the status page in front; returns its root.
pub(super) fn open_status(name: &str) -> Result<String, ToolError> {
    if let Some(root) = status_root(name)? {
        return Ok(root);
    }
    open_own_player(name)?;
    // Let PlayerReport's SecondaryTabsList finish binding the viewed player's id.
    pause();
    if secondary_tabs::open_current_by_event(STATUS_PANEL)?
        && let Some(root) = poll_for(WAIT_TRIES, || status_root(name))?
    {
        return Ok(root);
    }
    let tab = shown_labelled(json!({ "type": "SIText" }), &[TRANSFER_TAB])?
        .into_iter()
        .find(|text| text.under(SECONDARY_TABS))
        .ok_or_else(|| not_confirmed("status", "the player report shows no transfer tab"))?;
    press(&tab)?;
    let entry = wait_for("status", "the transfer menu opening", || {
        let Some(menu) = element_named(MENU)? else {
            return Ok(None);
        };
        Ok(find(json!({ "name": STATUS_NAV, "under": menu.path }))?
            .into_iter()
            .next())
    })?;
    press(&entry)?;
    wait_for_panel("status", STATUS_PANEL)?;
    wait_for("status", "the status page binding", || status_root(name))
}

fn status_texts(root: &str) -> Result<Vec<Element>, ToolError> {
    // The tab not in front keeps its dropdown bound but hidden: read it all.
    find(json!({ "type": "SIText", "under": root }))
}

/// Whether `tab` (`transfer-status-tab` or `loan-status-tab`) exists and is shown on the status
/// page. Some players have no loan status tab (for example when ineligible for loan); transfer
/// status and asking price do not depend on it (#71).
fn has_tab(root: &str, tab: &str) -> Result<bool, ToolError> {
    Ok(find(json!({ "name": tab, "under": root }))?
        .into_iter()
        .any(|button| named(&button, tab) && button.shown))
}

/// Bring the transfer or the loan tab to the front.
fn show_tab(root: &str, tab: &str) -> Result<(), ToolError> {
    let button = find(json!({ "name": tab, "under": root }))?
        .into_iter()
        .find(|button| named(button, tab))
        .ok_or_else(|| not_confirmed("status", format!("the status page shows no {tab}")))?;
    press(&button)?;
    pause();
    Ok(())
}

/// The button that opens a status dropdown.
fn dropdown_button(root: &str, dropdown: &str) -> Result<Element, ToolError> {
    let container = find(json!({ "name": dropdown, "under": root }))?
        .into_iter()
        .find(|element| named(element, dropdown))
        .ok_or_else(|| not_confirmed("status", format!("the status page shows no {dropdown}")))?;
    shown(json!({ "type": "SIDropdown", "under": container.path }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed("status", format!("{dropdown} is not in front")))
}

/// Open the menu behind `button` and choose the first option `want` accepts, or with no `want`
/// only read the options. The menu is closed by choosing again what the control shows
/// (`current`), which changes nothing. Returns the options and whether `want` found one.
fn pick(
    button: &Element,
    want: Option<&dyn Fn(&str) -> bool>,
    current: Option<&str>,
) -> Result<(Vec<String>, bool), ToolError> {
    press(button)?;
    let options = wait_for("status", "the options showing", || {
        let Some(menu) = element_named(MENU)? else {
            return Ok(None);
        };
        let options: Vec<Element> = texts_under(&menu.path)?
            .into_iter()
            .filter(|text| text.under(MENU_ROOT) && named(text, "text") && plain(text).is_some())
            .collect();
        Ok((!options.is_empty()).then_some(options))
    })?;
    let labels: Vec<String> = options.iter().filter_map(plain).collect();
    let chosen = want.and_then(|want| labels.iter().position(|label| want(label)));
    let same = current.and_then(|current| position(&labels, current));
    match chosen.or(same) {
        Some(at) => {
            press(&options[at])?;
        }
        // Nothing to choose that changes nothing: the back button closes the menu, and the page.
        None => close_menu("status")?,
    }
    wait_for("status", "the options closing", || {
        Ok(element_named(MENU)?
            .map(|menu| texts_under(&menu.path))
            .transpose()?
            .is_none_or(|texts| !texts.iter().any(|text| text.under(MENU_ROOT)))
            .then_some(()))
    })?;
    Ok((labels, chosen.is_some()))
}

/// What a status dropdown shows, read with its tab in front: the tab behind keeps its text empty.
fn selection(root: &str, tab: &str, dropdown: &str) -> Result<Option<String>, ToolError> {
    show_tab(root, tab)?;
    Ok(shown(json!({ "type": "SIText", "under": root }))?
        .iter()
        .filter(|text| text.under(dropdown) && text.under(SELECTION))
        .find_map(plain))
}

/// Choose `want` in a status dropdown (on the tab `tab`), or only list its options with no `want`.
/// Returns the options and what the dropdown showed before.
fn choose(
    root: &str,
    tab: &str,
    dropdown: &str,
    want: Option<&str>,
) -> Result<(Vec<String>, Option<String>), ToolError> {
    let current = selection(root, tab, dropdown)?;
    let button = dropdown_button(root, dropdown)?;
    let accepts = |label: &str| want.is_some_and(|want| label.eq_ignore_ascii_case(want));
    let (labels, chosen) = pick(
        &button,
        want.is_some().then_some(&accepts as &dyn Fn(&str) -> bool),
        current.as_deref(),
    )?;
    if let Some(want) = want
        && !chosen
    {
        return Err(invalid_choice(dropdown, want, &labels));
    }
    Ok((labels, current))
}

/// Set the asking price to the preset worth `euros`: the game takes the price from its presets
/// (the estimated value, then fixed steps) and refuses an amount typed into the field.
fn set_asking(root: &str, euros: i64) -> Result<Value, ToolError> {
    show_tab(root, TRANSFER_STATUS_TAB)?;
    let field = element_named(ASKING_PRICE)?
        .ok_or_else(|| not_confirmed("status", "the status page shows no asking price"))?;
    let shows = || -> Result<Option<String>, ToolError> {
        Ok(shown(json!({ "type": "SIText", "under": field.path }))?
            .iter()
            .filter(|text| text.under("combobox") && text.name.is_none())
            .find_map(plain))
    };
    let button = shown(json!({ "type": "SIButton", "under": field.path }))?
        .into_iter()
        .find(|button| button.under("combobox") && plain(button).is_none())
        .ok_or_else(|| not_confirmed("status", "the asking price shows no preset list"))?;
    let current = shows()?;
    let accepts = |label: &str| parse_money(label) == Some(euros);
    let (presets, chosen) = pick(&button, Some(&accepts), current.as_deref())?;
    if !chosen {
        return Err(ToolError::invalid(
            format!("asking_price {euros} is not one of the game's presets"),
            "Pass the euros of one of the presets (details.presets): the game takes no other amount.",
        )
        .with_details(json!({
            "presets": presets
                .iter()
                .map(|label| json!({ "label": label, "euros": parse_money(label) }))
                .collect::<Vec<_>>(),
        })));
    }
    let shown_now = wait_for("status", "the asking price showing", || {
        Ok(shows()?.filter(|text| parse_money(text) == Some(euros)))
    })?;
    Ok(json!({ "euros": euros, "shows": shown_now }))
}

/// The `game_transfer_status` tool: read or set one of the club's players' transfer status, loan
/// status and asking price.
pub fn transfer_status(arguments: &Value) -> ToolResult {
    let name = required_name(arguments)?;
    let transfer = arguments.get("transfer_status").and_then(Value::as_str);
    let loan = arguments.get("loan_status").and_then(Value::as_str);
    let asking = arguments.get("asking_price").and_then(Value::as_i64);
    if asking.is_some_and(|asking| asking < 0) {
        return Err(ToolError::invalid(
            "asking_price must not be negative",
            "Pass the asking price in euros.",
        ));
    }
    let root = open_status(&name)?;
    // `status_root` accepts `LeftFrame` so read-only pages do not time out waiting for absent
    // edit tabs; give editable pages a few frames to finish binding `transfer-status-tab` before
    // concluding it is absent (#71).
    let has_transfer_tab = poll_for(READ_BACK_TRIES, || {
        Ok(has_tab(&root, TRANSFER_STATUS_TAB)?.then_some(()))
    })?
    .is_some();
    let has_loan_tab = has_tab(&root, LOAN_STATUS_TAB)?;
    if !has_transfer_tab && (transfer.is_some() || asking.is_some()) {
        let current = parse_transfer_status(&status_texts(&root)?);
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{name}'s transfer status page has no editable transfer controls"),
            "The player may belong to another club or to a B/youth squad whose transfers are delegated; read their profile or check staff responsibilities.",
        )
        .with_details(json!({ "status": current })));
    }
    if !has_loan_tab && loan.is_some() {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{name}'s transfer status page has no loan status tab"),
            "Leave loan_status out to read or change transfer_status and asking_price alone.",
        ));
    }
    // The loan tab first (when present), so the transfer tab, which holds the asking price, ends
    // in front.
    let (loan_options, loan_was) = if has_loan_tab {
        choose(&root, LOAN_STATUS_TAB, LOAN_DROPDOWN, loan)?
    } else {
        (Vec::new(), None)
    };
    let (transfer_options, transfer_was) = if has_transfer_tab {
        choose(&root, TRANSFER_STATUS_TAB, TRANSFER_DROPDOWN, transfer)?
    } else {
        (Vec::new(), None)
    };
    let mut before = parse_transfer_status(&status_texts(&root)?);
    before["transfer_status"] = json!(transfer_was);
    before["loan_status"] = json!(loan_was);
    let options = json!({ "transfer_status": transfer_options, "loan_status": loan_options });
    let asking_set = match asking {
        Some(euros) => Some(set_asking(&root, euros)?),
        None => None,
    };
    let changing = transfer.is_some() || loan.is_some() || asking.is_some();
    if !changing {
        return Ok(json!({
            "player": name,
            "status": before,
            "options": options,
            "next_step": "Pass transfer_status or loan_status (one of options) and asking_price to change them; the change is confirmed on the page.",
        }));
    }
    let confirm = find(json!({ "name": STATUS_CONFIRM, "under": root }))?
        .into_iter()
        .find(|button| named(button, STATUS_CONFIRM) && button.under(STATUS_ACTIONS))
        .ok_or_else(|| not_confirmed("status", "the status page shows no confirm button"))?;
    press(&confirm)?;
    // A confirmation, when the game asks one, opens over the next frames.
    pause();
    pause();
    let mut dialog = None;
    wait_tries("status", "the change being kept", CONFIRM_TRIES, || {
        if dialog.is_none() && panel_open(CONFIRM_DIALOG)? {
            dialog = Some(answer_dialog(true)?);
        }
        status_root(&name)
    })?;
    show_tab(&root, TRANSFER_STATUS_TAB)?;
    let mut after = parse_transfer_status(&status_texts(&root)?);
    after["loan_status"] = json!(if has_loan_tab {
        selection(&root, LOAN_STATUS_TAB, LOAN_DROPDOWN)?
    } else {
        None
    });
    after["transfer_status"] = json!(selection(&root, TRANSFER_STATUS_TAB, TRANSFER_DROPDOWN)?);
    let kept = |key: &str, want: Option<&str>| {
        want.is_none_or(|want| {
            after[key]
                .as_str()
                .is_some_and(|shown| shown.eq_ignore_ascii_case(want))
        })
    };
    let asking_kept = asking.is_none_or(|want| {
        after["asking_price"]["euros"]
            .as_i64()
            .is_some_and(|shown| shown == want)
    });
    if !(kept("transfer_status", transfer) && kept("loan_status", loan) && asking_kept) {
        return Err(not_confirmed(
            "status",
            if !asking_kept {
                "the page does not show the asking price set after confirming"
            } else {
                "the page does not show the status set after confirming"
            },
        )
        .with_details(json!({
            "step": "status",
            "asking_price": asking_set,
            "status": after,
            "dialog": dialog,
        })));
    }
    Ok(json!({
        "player": name,
        "before": before,
        "status": after,
        "asking_price": asking_set,
        "dialog": dialog,
        "confirmed": true,
        "next_step": "Clubs answer a listing with offers over the next days: call game_advance, then read the offers with this tool (status.interest) or game_inbox_list.",
    }))
}
