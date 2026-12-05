//! Offering one of the club's own players to other clubs (`game_player_offer_to_clubs`).
//!
//! His transfer folder's "Oferecer via TransferRoom" / "Offer via TransferRoom" opens
//! `TransferOfferTool`, the card our own **transfer offer** uses, with the director of football
//! asking "Quer oferecer … a outros clubes?" and two actions: "Oferecer jogador" / "Offer Player"
//! and "Discutir criação de interesse no mercado". Mapped live on 2026-12-04, in Portuguese and
//! English, on a Benfica save:
//!
//! - The card offers him as a transfer or, with its loan button, as a loan; the loan terms are
//!   the same `loan-offer-scroll` an outgoing loan offer shows.
//! - "Objectivos (N)" / "Targets (N)" (`propose-clubs-button`) opens `TransferOfferTargetsBlock`:
//!   a club picker ("Escolhe um clube") whose first level lists categories (interested clubs,
//!   pitch opportunities, affiliates, human clubs; a category with no club is disabled), each a
//!   `ChildDropdown` listing clubs (a club chosen leaves its list); the chosen clubs; four
//!   exclusion checkboxes; and Cancelar / Confirmar (`button-primary-label`). Once confirmed, the
//!   card counts the targets, and the director's notes name the club when there is one ("será
//!   enviada para Pyramids") or say "os clubes que foram escolhidos como alvo" when there are more.
//! - Switching between transfer and loan drops the chosen targets, so the kind is set first.
//! - Undo takes back the targets, the switch and the checkboxes, one press each. The card keeps
//!   them, and its Undo history, between visits.
//! - "Oferecer jogador" sends at once, with no question, and closes the card. With no target it
//!   still sends; which clubs get it is not shown. Until the clubs answer (within days, by inbox
//!   message: "Pyramids rejeita apresentar proposta por Heorhii Sudakov", "Nenhuma proposta por
//!   Kamiński") the transfer folder lists no "Oferecer via TransferRoom"; no entry takes the offer
//!   back.

use serde_json::{Value, json};

use super::*;
use crate::game::player_actions;

const STEP: &str = "offer to clubs";
/// The card's action that sends the offer. It has no label id (ADR 0013).
/// Action labels that send the offer to clubs (fallback when an older bridge predates
/// `ui_bindings`; on a current bridge `OFFER_PLAYER_RESPONSE` locates the button by its bound
/// `ActionResponseValue` in any language, #96).
const OFFER_PLAYER: [&str; 2] = ["Oferecer jogador", "Offer Player"];
/// FourCC `"ngpp"` (`0x6e677070`): bound `ActionResponseValue` for "Offer Player" / "Oferecer
/// jogador" on `TransferOfferTool` (`Event: 32`, captured live 2026-12-05, #96).
const OFFER_PLAYER_RESPONSE: i64 = 1_852_272_752;
const TARGETS_BUTTON: &str = "propose-clubs-button";
const TARGETS_BLOCK: &str = "TransferOfferTargetsBlock";
/// The picker's dropdown opener, inside the targets block.
const TARGET_PICKER: &str = "SelectionField";
const TARGETS_SELECTED: &str = "FrameTargetsSelectedText";
/// The chosen clubs list under the picker's frame, in a scroll view's content.
const TARGET_FRAME: &str = "FrameDropdown";
const TARGET_LIST: &str = "unity-content-container";
const CONFIRM: &str = "button-primary-label";
const CANCEL: &str = "button-base-label";
const MENU_ROW: &str = "DropdownRow";
const CHILD_DROPDOWN: &str = "ChildDropdown";
const LOAN_FRAME: &str = "loan-offer-scroll";
/// The card's two checkboxes beside its terms: list him (transfer or loan list) and keep
/// exploring offers until a date. The tool never ticks them; it reports them.
const LIST_FRAMES: [&str; 2] = ["transfer-list-frame", "loan-list-frame"];
const EXPLORE_FRAME: &str = "offer-to-clubs-frame";

/// What the caller asked for.
pub(crate) struct Request {
    pub(crate) name: String,
    pub(crate) loan: bool,
    pub(crate) targets: Vec<String>,
    pub(crate) submit: bool,
}

pub(crate) fn request(arguments: &Value) -> Result<Request, ToolError> {
    let name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "name is required",
                "Pass the name of one of your players, for example from save_squad_list.",
            )
        })?
        .to_string();
    let loan = match arguments.get("kind").and_then(Value::as_str) {
        None | Some("transfer") => false,
        Some("loan") => true,
        Some(other) => {
            return Err(ToolError::invalid(
                format!("kind {other:?} is not transfer or loan"),
                "Pass kind transfer (the default) or loan.",
            ));
        }
    };
    let mut targets: Vec<String> = Vec::new();
    if let Some(list) = arguments.get("targets") {
        let Some(list) = list.as_array() else {
            return Err(ToolError::invalid(
                "targets must be a list of club names",
                "Pass targets as club names, for example [\"Pyramids\"]; read the clubs offered with submit false first.",
            ));
        };
        for club in list {
            let club = club
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ToolError::invalid(
                        "each target must be a club's name",
                        "Pass targets as club names, as the picker lists them.",
                    )
                })?;
            if !targets.iter().any(|seen| same_club(seen, club)) {
                targets.push(club.to_string());
            }
        }
    }
    let submit = arguments
        .get("submit")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(Request {
        name,
        loan,
        targets,
        submit,
    })
}

fn same_club(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The number a "Objectivos (N)" / "Targets (N)" or "N alvos seleccionados" text holds.
pub(crate) fn count_in(text: &str) -> Option<u32> {
    let inside = match (text.find('('), text.find(')')) {
        (Some(open), Some(close)) if open < close => &text[open + 1..close],
        _ => text,
    };
    let digits: String = inside
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// The note in the director's considerations that names the clubs the offer goes to, and whether
/// it names every one of `targets`.
pub(crate) fn sent_to_note(considerations: &[String], targets: &[String]) -> Option<String> {
    considerations
        .iter()
        .find(|note| {
            !targets.is_empty()
                && targets
                    .iter()
                    .all(|club| note.to_lowercase().contains(&club.to_lowercase()))
        })
        .cloned()
}

fn targets_button() -> Result<Element, ToolError> {
    element_named(TARGETS_BUTTON)?
        .ok_or_else(|| not_confirmed(STEP, "the offer card shows no targets button"))
}

/// The targets count the card's button shows.
fn target_count() -> Result<Option<u32>, ToolError> {
    let button = targets_button()?;
    Ok(texts_under(&button.path)?
        .iter()
        .filter_map(plain)
        .find_map(|text| count_in(&text)))
}

fn checkbox(frame: &str) -> Result<Option<bool>, ToolError> {
    Ok(shown(json!({ "type": "SICheckBox" }))?
        .into_iter()
        .find(|el| el.under(frame))
        .map(|el| el.value.as_deref() == Some("true")))
}

/// The card's state that this tool reads back: the kind, the targets count and the checkboxes.
fn card_state() -> Result<Value, ToolError> {
    let loan = element_named(LOAN_FRAME)?.is_some();
    let list = if loan { LIST_FRAMES[1] } else { LIST_FRAMES[0] };
    // The explore checkbox sits in the frame that also holds the list one.
    let explore = shown(json!({ "type": "SICheckBox" }))?
        .into_iter()
        .find(|el| el.under(EXPLORE_FRAME) && !LIST_FRAMES.iter().any(|f| el.under(f)))
        .map(|el| el.value.as_deref() == Some("true"));
    Ok(json!({
        "kind": if loan { "loan" } else { "transfer" },
        "targets": target_count()?,
        "list_player": checkbox(list)?,
        "explore_offers": explore,
    }))
}

fn targets_block() -> Result<Option<Element>, ToolError> {
    element_named(TARGETS_BLOCK)
}

fn open_block() -> Result<Element, ToolError> {
    if let Some(open) = targets_block()? {
        return Ok(open);
    }
    press(&targets_button()?)?;
    wait_for(STEP, "the targets picker opening", targets_block)
}

/// The rows of open level `level` of the shared dropdown host (0 the categories, 1 a category's
/// clubs); none while it is closed.
fn menu_rows(level: usize) -> Result<Vec<Element>, ToolError> {
    let Some(host) = element_named(MENU)? else {
        return Ok(Vec::new());
    };
    let under = format!("{}/{level}", host.path);
    shown(json!({ "type": MENU_ROW, "under": under }))
}

fn row_label(row: &Element) -> Result<Option<String>, ToolError> {
    Ok(texts_under(&row.path)?.iter().find_map(plain))
}

fn open_picker(block: &Element) -> Result<Vec<Element>, ToolError> {
    if menu_rows(0)?.is_empty() {
        let picker = shown(json!({ "name": TARGET_PICKER, "under": block.path }))?
            .into_iter()
            .next()
            .ok_or_else(|| not_confirmed(STEP, "the targets picker shows no club dropdown"))?;
        press(&picker)?;
    }
    wait_for(STEP, "the club dropdown opening", || {
        let rows = menu_rows(0)?;
        Ok((!rows.is_empty()).then_some(rows))
    })
}

/// Open a category's clubs. Returns its clubs' rows, each with its label.
fn open_category(category: &Element) -> Result<Vec<(String, Element)>, ToolError> {
    let opener = shown(json!({ "name": CHILD_DROPDOWN, "under": category.path }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(STEP, "a target category has no list of clubs"))?;
    press(&opener)?;
    let rows = wait_for(STEP, "a target category's clubs showing", || {
        let rows = menu_rows(1)?;
        Ok((!rows.is_empty()).then_some(rows))
    })?;
    let mut clubs = Vec::new();
    for row in rows {
        if let Some(label) = row_label(&row)? {
            clubs.push((label, row));
        }
    }
    Ok(clubs)
}

/// Close the club dropdown if it is still open: its opener hides it again.
fn close_picker(block: &Element) -> Result<(), ToolError> {
    if menu_rows(0)?.is_empty() {
        return Ok(());
    }
    if let Some(picker) = shown(json!({ "name": TARGET_PICKER, "under": block.path }))?
        .into_iter()
        .next()
    {
        press(&picker)?;
    }
    let _ = poll_for(MENU_TRIES, || Ok(menu_rows(0)?.is_empty().then_some(())))?;
    Ok(())
}

/// Every category the picker lists, with its clubs (a disabled category lists none).
fn read_categories(block: &Element) -> Result<Vec<Value>, ToolError> {
    let mut categories = Vec::new();
    let count = open_picker(block)?.len();
    for index in 0..count {
        let rows = open_picker(block)?;
        let Some(row) = rows.get(index) else { break };
        let label = row_label(row)?.unwrap_or_default();
        let clubs: Vec<String> = if row.enabled {
            open_category(row)?
                .into_iter()
                .map(|(club, _)| club)
                .collect()
        } else {
            Vec::new()
        };
        categories.push(json!({ "category": label, "clubs": clubs }));
    }
    close_picker(block)?;
    Ok(categories)
}

/// The clubs the targets picker shows chosen.
fn chosen(block: &Element) -> Result<Vec<String>, ToolError> {
    Ok(shown(json!({ "type": "SIText", "under": block.path }))?
        .into_iter()
        .filter(|text| text.under(TARGET_FRAME) && text.under(TARGET_LIST))
        .filter_map(|text| plain(&text))
        .collect())
}

fn selected_count(block: &Element) -> Result<Option<u32>, ToolError> {
    Ok(shown(json!({ "type": "SIText", "under": block.path }))?
        .into_iter()
        .filter(|text| text.under(TARGETS_SELECTED))
        .find_map(|text| plain(&text).and_then(|t| count_in(&t))))
}

/// Choose `club` from whichever category lists it, and read it back among the chosen.
fn choose(block: &Element, club: &str) -> Result<(), ToolError> {
    let count = open_picker(block)?.len();
    for index in 0..count {
        let rows = open_picker(block)?;
        let Some(row) = rows.get(index) else { break };
        if !row.enabled {
            continue;
        }
        let clubs = open_category(row)?;
        if let Some((_, entry)) = clubs.iter().find(|(label, _)| same_club(label, club)) {
            press(entry)?;
            let _ = poll_for(MENU_TRIES, || Ok(menu_rows(0)?.is_empty().then_some(())))?;
            close_picker(block)?;
            return wait_for(STEP, "the club showing among the chosen targets", || {
                Ok(chosen(block)?
                    .iter()
                    .any(|shown| same_club(shown, club))
                    .then_some(()))
            });
        }
    }
    close_picker(block)?;
    Err(ToolError::new(
        Code::NotFound,
        Backend::GameBridge,
        format!("no target category lists {club:?}"),
        "Read the clubs each category lists with submit false (categories), and pass one of them.",
    )
    .with_details(json!({ "categories": read_categories(block)? })))
}

fn press_named_under(block: &Element, name: &str) -> Result<(), ToolError> {
    let button = shown(json!({ "type": "SIButton", "name": name, "under": block.path }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(STEP, format!("the targets picker shows no {name}")))?;
    press(&button)?;
    wait_for(STEP, "the targets picker closing", || {
        Ok(targets_block()?.is_none().then_some(()))
    })
}

/// Undo every edit and leave the card by its back button, which sends nothing.
fn unwind_and_leave() -> Result<u32, ToolError> {
    if let Some(open) = targets_block()? {
        close_picker(&open)?;
        press_named_under(&open, CANCEL)?;
    }
    let undone = offer_terms::unwind_all();
    let left = leave_card(OFFER_TOOL);
    let undone = undone?;
    left?;
    Ok(undone)
}

/// The error to report once the card was edited: `error`, after undoing the edits; when undoing
/// fails too, that failure, since the card then still holds them.
fn abandon_card(error: ToolError) -> ToolError {
    match unwind_and_leave() {
        Ok(_) => error,
        Err(undo) => {
            let mut details = undo
                .details
                .as_deref()
                .cloned()
                .unwrap_or_else(|| json!({}));
            details["cause"] = json!(error.message);
            undo.with_details(details)
        }
    }
}

/// Shape the open card: the kind, then the targets. Returns the clubs chosen as the picker shows
/// them.
fn shape(root: &str, request: &Request, offer: &Value) -> Result<Vec<String>, ToolError> {
    let is_loan = element_named(LOAN_FRAME)?.is_some();
    match (request.loan, is_loan) {
        (true, false) => switch_to_loan(root, offer)?,
        (false, true) => switch_to_transfer(root)?,
        _ => {}
    }
    if request.targets.is_empty() {
        return Ok(Vec::new());
    }
    let block = open_block()?;
    for club in &request.targets {
        choose(&block, club)?;
    }
    let shown = chosen(&block)?;
    let count = selected_count(&block)?;
    if count != Some(request.targets.len() as u32) {
        return Err(not_confirmed(
            STEP,
            format!(
                "the picker shows {count:?} targets chosen, not the {} asked for",
                request.targets.len()
            ),
        )
        .with_details(json!({ "step": STEP, "chosen": shown })));
    }
    press_named_under(&block, CONFIRM)?;
    let on_card = wait_for(STEP, "the card counting the targets", || {
        Ok(target_count()?.filter(|n| *n == request.targets.len() as u32))
    });
    on_card.map_err(|_| {
        not_confirmed(
            STEP,
            "the card's targets button does not count the clubs chosen",
        )
    })?;
    Ok(shown)
}

/// The `game_player_offer_to_clubs` tool.
pub fn offer_to_clubs(arguments: &Value) -> ToolResult {
    let request = request(arguments)?;
    let (shown_name, entry) = player_actions::open_offer_to_clubs(&request.name)?;
    wait_for_panel(STEP, OFFER_TOOL)?;
    // The card offering a player shows no total cost; its targets button is its own.
    if let Err(error) = wait_for(STEP, "the card's targets button showing", || {
        element_named(TARGETS_BUTTON)
    }) {
        let _ = leave_card(OFFER_TOOL);
        return Err(error);
    }
    // Edits an earlier visit left (targets, the kind, checkboxes) would go out with this offer.
    let earlier_edits = offer_terms::unwind_all().map_err(abandon_card)?;
    let root = card_root(OFFER_TOOL, TARGETS_BUTTON)?;
    let offer = parse_offer(&card_texts(&root)?);
    let opened = card_state()?;

    // Read before any club is chosen: the picker drops a chosen club from its category.
    let categories = if request.submit {
        None
    } else {
        match open_block().and_then(|block| {
            let categories = read_categories(&block);
            press_named_under(&block, CANCEL)?;
            categories
        }) {
            Ok(categories) => Some(categories),
            Err(error) => return Err(abandon_card(error)),
        }
    };
    let chosen = match shape(&root, &request, &offer) {
        Ok(chosen) => chosen,
        Err(error) => return Err(abandon_card(error)),
    };
    let root = card_root(OFFER_TOOL, TARGETS_BUTTON)?;
    let shaped = parse_offer(&card_texts(&root)?);
    let state = card_state()?;
    let considerations: Vec<String> = shaped["considerations"]
        .as_array()
        .map(|notes| {
            notes
                .iter()
                .filter_map(|note| note.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let note = sent_to_note(&considerations, &request.targets);
    let mut reply = json!({
        "player": shown_name,
        "entry": entry,
        "kind": state["kind"],
        "targets": chosen,
        "sent_to": note,
        "card": state,
        "opened_as": opened,
        "earlier_edits_undone": earlier_edits,
        "says": shaped["says"],
        "actions": shaped["actions"],
        "considerations": considerations,
        "player_info": shaped["player_info"],
    });
    if state["list_player"] == json!(true) {
        // The game ticks it on a loan (live 2026-12-04): the offer then lists him too.
        reply["note"] = json!(format!(
            "The card's list checkbox is ticked, as the game sets it on a {}: sending the offer also lists him, at once or after the next day, and he stays listed after the clubs answer (game_transfer_status reads his status).",
            state["kind"].as_str().unwrap_or("offer")
        ));
    }
    if !request.submit {
        let undone = unwind_and_leave()?;
        reply["categories"] = json!(categories);
        reply["submitted"] = json!(false);
        reply["undone"] = json!(undone);
        reply["next_step"] = json!(
            "Nothing was sent and the card's edits were undone. Call again with submit true to offer him; targets (club names from categories) chooses the clubs; without targets the offer goes out with no club chosen."
        );
        return Ok(reply);
    }

    let texts = card_texts(&root)?;
    let bound_label = crate::game::ui::speak_to_action_label(OFFER_PLAYER_RESPONSE)?;
    let Some(button) = action_texts(&texts)
        .into_iter()
        .find(|text| {
            plain(text).is_some_and(|label| {
                bound_label
                    .as_deref()
                    .is_some_and(|want| label.eq_ignore_ascii_case(want))
                    || (bound_label.is_none() && matches_any(&label, &OFFER_PLAYER))
            })
        })
        .cloned()
    else {
        return Err(abandon_card(
            not_confirmed(STEP, "the offer card shows no action offering the player")
                .with_details(json!({ "step": STEP, "actions": shaped["actions"] })),
        ));
    };
    let pressed = plain(&button).unwrap_or_default();
    press(&button)?;
    wait_for_panel_closed(STEP, OFFER_TOOL).map_err(already_sent)?;
    let listed = player_actions::offer_to_clubs_listed(&shown_name).map_err(already_sent)?;
    if listed {
        return Err(already_sent(not_confirmed(
            STEP,
            format!(
                "after {pressed:?} the transfer menu of {shown_name} still lists {entry:?}, so the offer may not have gone out"
            ),
        )));
    }
    reply["submitted"] = json!(true);
    reply["pressed"] = json!(pressed);
    reply["entry_listed"] = json!(false);
    reply["next_step"] = json!(
        "The offer went out and cannot be taken back. The clubs answer by inbox message within days (game_advance, then game_inbox_list); until then his transfer menu lists no offer to clubs."
    );
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_targets_count_is_read_in_either_language() {
        assert_eq!(count_in("Objectivos (0)"), Some(0));
        assert_eq!(count_in("Targets (2)"), Some(2));
        assert_eq!(count_in("1 alvos seleccionados"), Some(1));
        assert_eq!(count_in("1 Targets selected"), Some(1));
        assert_eq!(count_in("Objectivos"), None);
    }

    #[test]
    fn the_note_must_name_every_club_chosen() {
        let notes = vec![
            "O agente de Sudakov indicou que o cliente aceita.".to_string(),
            "The club's administrative staff indicate that this proposal will be sent to Pyramids and Al-Nasr.".to_string(),
        ];
        let both = ["Pyramids".to_string(), "al-nasr".to_string()];
        assert_eq!(sent_to_note(&notes, &both), Some(notes[1].clone()));
        let other = ["Pyramids".to_string(), "Porto".to_string()];
        assert_eq!(sent_to_note(&notes, &other), None);
        assert_eq!(sent_to_note(&notes, &[]), None);
    }

    #[test]
    fn a_request_takes_the_kind_and_drops_repeated_targets() {
        let request = request(&json!({
            "name": " Sudakov ",
            "kind": "loan",
            "targets": ["Pyramids", "pyramids ", "Leeds"],
        }))
        .unwrap();
        assert_eq!(request.name, "Sudakov");
        assert!(request.loan);
        assert_eq!(request.targets, ["Pyramids", "Leeds"]);
        assert!(!request.submit);
        assert!(super::request(&json!({ "name": "A", "kind": "swap" })).is_err());
        assert!(super::request(&json!({ "name": "A", "targets": "Pyramids" })).is_err());
        assert!(super::request(&json!({ "kind": "loan" })).is_err());
    }
}
