//! An incoming offer for one of the club's own players (`TradeOfferTool`), opened from its inbox
//! message ("Ver Prop."): who offers what for what, the Director of Football's advice, and the
//! answer, accept or reject.
//!
//! Mapped live on 2026-12-01 on an MLS trade from Inter Miami: the card's bubbles and actions are
//! the interaction hub's (as on the transfer offer and contract cards); the items sit in two
//! sections, `items-to-be-received-text` then `items-offered-text`, each the club's name and then
//! rows of a kind (`primary-text`) and its value.
//!
//! A plain cash offer (Stoke for Ennali, live 2026-12-01) opens `TransferOfferTool` instead, the
//! card our own **transfer offer** uses, read by `parse_offer`; it is told from ours by its
//! answers ("Aceitar Proposta", "Rejeitar Proposta"). Accepting it closes the card at once, with
//! no confirmation.
//!
//! The same card opens empty of a receiving club when the manager asks to trade one of his own
//! players to the other MLS teams (the report's "Pedir para trocar para outras equipas da MLS"):
//! the given side holds the player and the minimum value, and the one action, "Fomentar o
//! negócio", shops the player to the league (`action: shop`). Mapped live on 2026-12-08 on
//! Houston's Duncan McGuire, and the minimum value was written and sent live in English on
//! 2026-12-23 (`minimum_value: {player, term, euros}`). The clubs' replies are dynamic-card news
//! messages (`NewsItemAction=71`, `DynamicCardId=424`) with a Trade Details attachment; live on
//! 2026-12-24 the inbox options offer `View Offer` (opens `TradeOfferTool`), `Reject` and
//! `Accept`, so `game_trade_offer` reads one as `kind: "trade_reply"` and answers it through its
//! inbox option (preview unless `apply: true`, then read-back `responded: true`).

use serde_json::{Value, json};

use super::*;
use crate::game::career::open_message;

pub(crate) const TRADE_TOOL: &str = "TradeOfferTool";
const RECEIVED: &str = "items-to-be-received-text";
const OFFERED: &str = "items-offered-text";
/// Where the received section ends: the recommendation and the whole-offer controls between the
/// two sections.
const SECTION_ENDS: [&str; 2] = ["assistant-recommendation-label", "entire-offer-text"];
const TRADE_TITLE: &str = "mls-trade-offer-text";
const ITEM_KIND: &str = "primary-text";
/// The "Adicionar" dropdowns and the "Confirmar" button inside the sections.
const SECTION_CONTROL: &str = "label";
/// The message action that opens the offer ("Ver Prop." / "View Offer").
const VIEW_ACTION: &[&str] = &["Ver Prop.", "Ver Proposta", "View Offer"];
/// FM27's dynamic-card news action for a club's reply to an MLS trade request (#414).
const DYNAMIC_TRADE_REPLY_ACTION: i64 = 71;
/// The card's answers, by their bound `ActionResponseValue` FourCC on current bridges (#96,
/// ADR 0012) and by the start of their label as a fallback on older bridges.
const RESPONSE_ACCEPT: i64 = 1_852_268_912; // "ngap"
const RESPONSE_REJECT: i64 = 1_852_273_258; // "ngrj"
const RESPONSE_ADVICE: i64 = 1_852_268_900; // "ngad"
const RESPONSE_NEGOTIATE: i64 = 1_852_272_231; // "ngng"
const RESPONSE_DOF_SUGGESTION: i64 = 1_849_970_502; // "nDOF"
/// "Fomentar o negócio" / "Instigate Trade" on our own trade request (live 2026-12-08).
const RESPONSE_SHOP: i64 = 1_852_272_752; // "ngpp"
/// "Make Offer" on the TradeOfferTool counteroffer builder (live 2026-12-24).
const RESPONSE_TRADE_MAKE_OFFER: i64 = 1_852_273_525; // "ngsu"

const ACCEPT: &[&str] = &["Aceitar", "Aceitar Proposta", "Accept", "Accept Offer"];
const REJECT: &[&str] = &["Rejeitar", "Rejeitar Proposta", "Reject", "Reject Offer"];
/// Exact localized labels accepted for the inbox-option fallback when a counteroffer reply card
/// shows no card-level Accept button (matched via `labels::is_label`, ADR 0013).
const INBOX_ACCEPT: &[&str] = &["Aceitar", "Accept", "Aceitar Proposta", "Accept Offer"];
/// Known non-accept inbox `action_id`s ("View Offer" and "Interact with Board", ADR 0012).
const VIEW_OFFER_ACTION_ID: i64 = 6;
const INTERACT_WITH_BOARD_ACTION_ID: i64 = 19;
/// The inbox response value FM27 uses for a dynamic-card trade reply's Reject option (#414).
const RESPONSE_TRADE_REPLY_REJECT: i64 = 5;
const ADVICE: &[&str] = &["Pedir opinião", "Ask For Advice"];
const ANSWERS: [(&str, i64, &[&str]); 3] = [
    ("accept", RESPONSE_ACCEPT, ACCEPT),
    ("reject", RESPONSE_REJECT, REJECT),
    ("advice", RESPONSE_ADVICE, ADVICE),
];
/// The action that sends the edited terms back as a counteroffer (fallback when an older bridge
/// predates `ui_bindings`; current bridges match `RESPONSE_NEGOTIATE`, #96).
const NEGOTIATE: &[&str] = &["Negociar Proposta", "Negotiate Offer"];
/// Reads while the card closes after a counteroffer.
const COUNTER_READS: u32 = 20;
/// Reads while the offer's message turns answered after a counteroffer.
const MESSAGE_READS: u32 = 10;
/// Reads after an answer while the card closes or a confirmation opens.
const ANSWER_READS: u32 = 15;

/// The trade builder's asset rows: each is a `frames-contract-terms` row inside the side's list,
/// with its kind (`primary-text`), a dropdown (`inputs-combobox-default-default`) or a money
/// field (`SILongField`), and a remove button. Its Add dropdown is the side's
/// `dropdown-secondary-leading-icon-trailing-icon-label`; its action buttons are the card's
/// `TitleFrame`/`StandardButton` actions.
const TRADE_ROW: &str = "frames-contract-terms";
const TRADE_ROW_TYPE: &str = "primary-text";
const TRADE_ROW_DROPDOWN: &str = "inputs-combobox-default-default";
const TRADE_ADD_DROPDOWN: &str = "dropdown-secondary-leading-icon-trailing-icon-label";
const TRADE_OFFERED_LIST: &str = "offered-items-list";
const TRADE_RECEIVED_LIST: &str = "received-items-list";
const TRADE_OFFERED_FRAME: &str = "offered-items-frame";
const TRADE_RECEIVED_FRAME: &str = "received-items-frame";
const TRADE_REMOVE_BUTTON: &str = "buttons-controls-pc-default";
const TRADE_UNDO_SWITCH: &str = "undo-enabled";
const TRADE_UNDO_BUTTON: &str = "button-base-leading-icon";
const TRADE_AMOUNT_PREVIEW: &str = "si-combobox__preview-element";
/// The card's submit action, by its key into `label_ids.rs` ("Fazer Proposta" / "Make Offer").
const TRADE_SEND_ACTION: [&str; 1] = ["Fazer Proposta"];
const TRADE_UNWIND_TRIES: u32 = 40;

/// One side of the offer: the club and its items in screen order.
#[derive(Default)]
struct Side {
    club: Option<String>,
    items: Vec<Value>,
    kind: Option<String>,
}

impl Side {
    fn take(&mut self, content: String, is_kind: bool) {
        if is_kind {
            if let Some(kind) = self.kind.replace(content) {
                self.items.push(json!({ "kind": kind, "value": null }));
            }
        } else if let Some(kind) = self.kind.take() {
            self.items.push(json!({ "kind": kind, "value": content }));
        } else if self.club.is_none() {
            self.club = Some(content);
        }
    }

    fn into_value(mut self) -> Value {
        if let Some(kind) = self.kind.take() {
            self.items.push(json!({ "kind": kind, "value": null }));
        }
        json!({ "club": self.club, "items": self.items })
    }
}

/// The offer card: the speaker, the advice, the actions, and what each club puts in.
pub(crate) fn parse_trade_offer(texts: &[Element]) -> Value {
    let card = parse_card(texts);
    let mut receive = Side::default();
    let mut give = Side::default();
    let mut section: Option<&mut Side> = None;
    for text in texts {
        if text.under(BUBBLE) || text.under(ACTION_FRAME) {
            continue;
        }
        if named(text, RECEIVED) {
            section = Some(&mut receive);
            continue;
        }
        if named(text, OFFERED) {
            section = Some(&mut give);
            continue;
        }
        if SECTION_ENDS.iter().any(|end| named(text, end)) {
            section = None;
            continue;
        }
        if named(text, SECTION_CONTROL) {
            continue;
        }
        let (Some(side), Some(content)) = (section.as_deref_mut(), plain(text)) else {
            continue;
        };
        side.take(content, named(text, ITEM_KIND));
    }
    json!({
        "kind": "trade",
        "title": texts.iter().filter(|text| named(text, TRADE_TITLE)).find_map(plain),
        "speaker": card["speaker"],
        "role": card["role"],
        "advice": card["says"],
        "actions": card["actions"],
        "receive": receive.into_value(),
        "give": give.into_value(),
    })
}

/// Which card an incoming offer opens.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Card {
    /// A trade of players, picks or allocation money (`TradeOfferTool`).
    Trade,
    /// A plain cash or loan offer (`TransferOfferTool`).
    Transfer,
}

impl Card {
    fn panel(self) -> &'static str {
        match self {
            Card::Trade => TRADE_TOOL,
            Card::Transfer => OFFER_TOOL,
        }
    }

    fn parse(self, texts: &[Element]) -> Value {
        match self {
            Card::Trade => parse_trade_offer(texts),
            Card::Transfer => parse_incoming_transfer(texts),
        }
    }
}

/// How many more reads a freshly opened cash offer gets to bind the offering club's name. The card
/// is recognised by its actions before `club-player-text` is filled: Inter's offer for Mosquera
/// read `club: null` right after "Ver Prop." while the same card read "Inter" moments later (live
/// 2026-12-09, #199).
const CLUB_BIND_READS: u32 = 6;

/// Parse the open card, giving a cash offer a few reads to bind the offering club's name. A card
/// that still names no club after them is returned as read, with `club: null`.
fn read_card(card: Card, root: &str) -> Result<Value, ToolError> {
    let first = card.parse(&card_texts(root)?);
    if card != Card::Transfer || !first["club"].is_null() {
        return Ok(first);
    }
    let mut last = first;
    let bound = poll_for(CLUB_BIND_READS, || {
        last = card.parse(&card_texts(root)?);
        Ok((!last["club"].is_null()).then(|| last.clone()))
    })?;
    Ok(bound.unwrap_or(last))
}

/// A cash offer for one of the club's players, in the shape of a trade's reply where it can be.
pub(crate) fn parse_incoming_transfer(texts: &[Element]) -> Value {
    let offer = parse_offer(texts);
    json!({
        "kind": "transfer",
        "title": null,
        "speaker": offer["speaker"],
        "role": offer["role"],
        "advice": offer["says"],
        "actions": offer["actions"],
        "club": offer["club"],
        "player": offer["player"],
        "terms": offer["terms"],
        "transfer_cost": offer["transfer_cost"],
        "total_cost": offer["total_cost"],
        "notes": offer["considerations"],
    })
}

/// Whether a `TransferOfferTool` card's actions answer another club's offer rather than send ours:
/// accept or reject on the card as it opened, "Negociar Proposta" once its terms are edited (the
/// card then drops the Portuguese accept and reject) or on the club's reply to a counteroffer.
pub(crate) fn is_incoming(actions: &[String]) -> bool {
    actions.iter().any(|action| {
        ANSWERS[..2]
            .iter()
            .any(|(_, _, labels)| action_starts_with(action, labels))
            || action_starts_with(action, NEGOTIATE)
    })
}

/// Whether the open `TransferOfferTool` carries any incoming-offer SpeakTo response FourCC
/// (`ngap` accept, `ngrj` reject, `ngng` negotiate) in `SI.Bindable.Bindings` (#96).
fn has_incoming_bound_action() -> Result<Option<bool>, ToolError> {
    let Some(reply) = bridge::ui_bound_records(
        Some("NewsResponseOptionalButtons"),
        &["ActionTitle", "ActionResponseValue"],
    )?
    else {
        return Ok(None);
    };
    let incoming = [RESPONSE_ACCEPT, RESPONSE_REJECT, RESPONSE_NEGOTIATE]
        .iter()
        .any(|&val| crate::game::ui::speak_to_action_label_from(&reply, val).is_some());
    Ok(Some(incoming))
}

/// Whether an action is the Director of Football's suggestion, which embeds his name: "Usar
/// sugestão de Mário Branco", "Use Mário Branco's Suggestion".
pub(crate) fn is_suggestion(action: &str) -> bool {
    let action = crate::game::labels::norm(action);
    action.starts_with("usar sugestão")
        || (action.starts_with("use ") && action.ends_with("suggestion"))
}

fn action_starts_with(text: &str, labels: &[&str]) -> bool {
    let text = crate::game::labels::norm(text);
    crate::game::labels::localized(labels)
        .iter()
        .any(|label| text.starts_with(label.as_str()))
}

fn panel_root(panel: &str) -> Result<Option<String>, ToolError> {
    Ok(find(json!({ "name": panel, "type": "Panel" }))?
        .into_iter()
        .next()
        .map(|panel| panel.path))
}

/// The open incoming offer card and its root.
fn trade_root() -> Result<Option<(Card, String)>, ToolError> {
    if panel_open(TRADE_TOOL)? {
        return Ok(panel_root(TRADE_TOOL)?.map(|root| (Card::Trade, root)));
    }
    if panel_open(OFFER_TOOL)?
        && let Some(root) = panel_root(OFFER_TOOL)?
    {
        if has_incoming_bound_action()? == Some(true) {
            return Ok(Some((Card::Transfer, root)));
        }
        let actions: Vec<String> = action_texts(&card_texts(&root)?)
            .into_iter()
            .filter_map(plain)
            .collect();
        if is_incoming(&actions) {
            return Ok(Some((Card::Transfer, root)));
        }
    }
    Ok(None)
}

/// Open the offer of the inbox message at `index` through its "Ver Prop." action. Returns the
/// card, its root and the message's id.
fn open_trade(
    index: i64,
    expected_id: Option<&str>,
) -> Result<(Card, String, Option<String>), ToolError> {
    let (message, actions) = open_message(Some(index))?;
    check_offer_id(expected_id, message.id.as_deref())?;
    let labels: Vec<String> = actions.iter().filter_map(plain).collect();
    let view = actions
        .iter()
        .find(|action| {
            plain(action).is_some_and(|label| action_starts_with(&label, VIEW_ACTION))
        })
        .ok_or_else(|| {
            let mut error = ToolError::invalid(
                format!(
                    "message {index} ({:?}) shows no offer to view: its actions are {labels:?}",
                    message.title
                ),
                "Pass the index of a message offering a trade or a transfer (game_inbox_list); an answered offer no longer shows one.",
            );
            error.details = Some(Box::new(json!({ "actions": labels })));
            error
        })?;
    press(view)?;
    let (card, root) = wait_for("trade", "the offer card", trade_root)?;
    Ok((card, root, message.id))
}

/// A dynamic-card trade reply (`NewsItemAction=71`): the inbox message shows a Trade Details
/// attachment with the offering club, what it offers and the player it wants, and its inbox
/// options may offer `View Offer` (opens `TradeOfferTool`), `Reject` and `Accept` (#414).
/// Returns `None` for any other message.
fn read_trade_reply(index: i64, expected_id: Option<&str>) -> Result<Option<Value>, ToolError> {
    let list = bridge::inbox_list(true, false)?;
    let Some(messages) = list["messages"].as_array() else {
        return Ok(None);
    };
    let mut matches = messages
        .iter()
        .filter(|message| message["index"] == json!(index));
    let Some(message) = matches.next() else {
        if list["partial"].as_bool() == Some(true) {
            return Err(not_confirmed(
                "trade reply",
                "the inbox list was incomplete and did not include this message; refresh the inbox and retry",
            ));
        }
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err(not_confirmed(
            "trade reply",
            "more than one inbox message has this index; refresh the inbox and retry",
        ));
    }
    if message["action"].as_i64() != Some(DYNAMIC_TRADE_REPLY_ACTION) {
        return Ok(None);
    }
    let (opened, _actions) = open_message(Some(index))?;
    let id = opened.id.as_deref();
    check_offer_id(expected_id, id)?;
    let (_attachments, texts, complete) = crate::game::advice::settled_texts(&opened.title)?;
    if !has_trade_details(&texts) {
        return Ok(None);
    }
    let reply = parse_trade_reply(
        &opened.title,
        id,
        message["body"].as_str(),
        &texts,
        complete,
    );
    let has_items = |key: &str| reply[key].as_array().is_some_and(|items| !items.is_empty());
    if !has_items("offered") && !has_items("traded_out") {
        return Ok(None);
    }
    let options_reply = bridge::inbox_options(index, true)?;
    let options = options_reply["options"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    Ok(Some(trade_reply_with_options(reply, message, options)))
}

/// Attach the inbox options and their answerability to a parsed trade reply.
pub(super) fn trade_reply_with_options(
    mut reply: Value,
    message: &Value,
    options: Vec<Value>,
) -> Value {
    let can_answer = options.iter().any(|option| {
        inbox_option_dispatchable(option)
            && (is_inbox_accept_option(option) || is_inbox_reject_option(option))
    });
    if let Some(object) = reply.as_object_mut() {
        object.insert("read_only".into(), json!(!can_answer));
        object.insert("can_respond".into(), message["can_respond"].clone());
        object.insert("responded".into(), message["responded"].clone());
        object.insert("options".into(), json!(options));
        object.insert(
            "next_step".into(),
            json!(if can_answer {
                "Call game_trade_offer again with action accept or reject (apply: false previews the inbox option; apply: true dispatches it and reads responded: true), or open View Offer with game_inbox_open_action to edit a counteroffer in TradeOfferTool."
            } else if message["responded"] == json!(true) {
                "This trade reply has already been answered."
            } else {
                "This trade reply offers no accept or reject inbox option; read it with game_trade_offer action read (or game_inbox_view)."
            }),
        );
    }
    reply
}

/// Whether the opened message carries the dynamic card's `Trade Details` attachment, not just
/// some other news item with the same action id.
pub(crate) fn has_trade_details(texts: &[Element]) -> bool {
    texts
        .iter()
        .any(|text| text.shown && text.under("Trade Details"))
}

/// The structured reply read from the Trade Details attachment texts (`buyingclubname`,
/// `sellingclubname`, `MSL` rows under `ItemsOffered` and `ItemsTradedOut`).
pub(crate) fn parse_trade_reply(
    title: &str,
    id: Option<&str>,
    fallback_body: Option<&str>,
    texts: &[Element],
    complete: bool,
) -> Value {
    let club = |name: &str| {
        texts
            .iter()
            .find(|text| text.shown && text.name.as_deref() == Some(name))
            .and_then(plain)
    };
    let body = texts
        .iter()
        .find(|text| text.shown && text.name.as_deref() == Some("MessageBodyText"))
        .and_then(plain)
        .or_else(|| fallback_body.map(str::to_string));
    let items = |section: &str| -> Vec<Value> {
        texts
            .iter()
            .filter(|text| {
                text.shown
                    && text.name.as_deref() == Some("MSL")
                    && text.under(section)
                    && !text.under("title_filter")
            })
            .filter_map(plain)
            .flat_map(|text| {
                text.lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(trade_reply_item)
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    json!({
        "kind": "trade_reply",
        "read_only": true,
        "message_id": id,
        "title": title,
        "body": body,
        "from_club": club("buyingclubname"),
        "to_club": club("sellingclubname"),
        "offered": items("ItemsOffered"),
        "traded_out": items("ItemsTradedOut"),
        "complete": complete,
        "next_step": "Read the reply's inbox options with game_inbox_options; accept or reject through the unique dispatchable inbox option, or open View Offer to build a counteroffer.",
    })
}

/// One attachment item: `"€275K (General Allocation money)"` keeps its amount and kind; a bare
/// name such as `"Duncan McGuire"` or `"1st Round Pick (2027)"` stays whole.
fn trade_reply_item(text: &str) -> Value {
    let text = text.trim();
    if let Some((value, kind)) = text.rsplit_once(" (")
        && let Some(kind) = kind.strip_suffix(')')
        && value.trim().chars().any(|c| matches!(c, '€' | '£' | '$'))
    {
        return json!({ "value": value.trim(), "kind": kind.trim() });
    }
    json!({ "value": text, "kind": null })
}

fn read_only_reply_error(reply: Value) -> ToolError {
    let mut error = ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        "this MLS trade reply offers no dispatchable accept or reject inbox option",
        "Read it with game_trade_offer action read (or game_inbox_view); inspect game_inbox_options and use action accept or reject when the reply offers them.",
    );
    error.details = Some(Box::new(json!({ "reply": reply })));
    error
}

/// Ensure the offer card for inbox message `index` is open.
///
/// While an offer card (`TransferOfferTool` or `TradeOfferTool`) is open, the portal behind it
/// hides its secondary tabs so reopening through the inbox fails (#75). When the open card already
/// shows `index`'s pending offer, reuse it; otherwise close the open card first and then open
/// `index` from the inbox.
fn resolve_trade_for_index(
    index: i64,
    expected_id: Option<&str>,
) -> Result<(Card, String, Option<String>), ToolError> {
    if let Some((card, root)) = trade_root()? {
        if card == Card::Transfer {
            let offer = read_card(card, &root)?;
            let player = offer["player"].as_str().unwrap_or_default();
            let club = offer["club"].as_str().unwrap_or_default();
            if let Some(message) = crate::game::career::message_at(index)?
                && message_names_offer(&message, player, club)
            {
                let id = message["id"].as_str().map(str::to_string);
                check_offer_id(expected_id, id.as_deref())?;
                return Ok((Card::Transfer, root, id));
            }
        }
        leave_card(card.panel())?;
    } else if panel_open(OFFER_TOOL)? {
        // An outgoing TransferOfferTool covers the portal the same way; close it before opening
        // the inbox.
        leave_card(OFFER_TOOL)?;
    }
    open_trade(index, expected_id)
}

fn check_offer_id(expected: Option<&str>, actual: Option<&str>) -> Result<(), ToolError> {
    if expected.is_some() && expected != actual {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "The inbox message changed while opening the offer.",
            "Refresh the inbox and open the intended offer again.",
        ));
    }
    Ok(())
}

fn offer_index(arguments: &Value) -> Result<(Option<i64>, Option<&str>), ToolError> {
    let Some(id) = arguments["message_id"].as_str() else {
        return Ok((arguments["index"].as_i64(), None));
    };
    let message = crate::game::career::message_by_id(id)?;
    let index = message
        .filter(|message| message["responded"] == false)
        .and_then(|message| message["index"].as_i64())
        .ok_or_else(|| {
            ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "The inbox no longer lists this offer as pending.",
                "Refresh the inbox to see which offers still need a response.",
            )
        })?;
    Ok((Some(index), Some(id)))
}

/// The `game_trade_offer` tool: read the incoming offer that is open, or the one an inbox message
/// holds, and optionally answer it.
pub fn trade_offer(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("read");
    if arguments.get("minimum_value").is_some() && action != "shop" {
        return Err(ToolError::invalid(
            "minimum_value is only valid on an outgoing MLS trade request",
            "Use action shop with the player and term exactly as the open card lists them.",
        ));
    }
    if action == "counter" {
        return counter(arguments);
    }
    if action == "shop" {
        return shop(arguments);
    }
    let answer = match action {
        "read" => None,
        _ => Some(
            ANSWERS
                .iter()
                .find(|(key, _, _)| *key == action)
                .map(|(_, response_value, labels)| (*response_value, *labels))
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!(
                            "action {action:?} is not read, accept, reject, advice, counter or shop"
                        ),
                        "Pass action read, accept, reject, advice, counter or shop.",
                    )
                })?,
        ),
    };
    let (index, expected_id) = offer_index(arguments)?;
    if let Some(index) = index
        && let Some(reply) = read_trade_reply(index, expected_id)?
    {
        return match action {
            "read" => Ok(reply),
            "accept" | "reject" => answer_trade_reply(
                index,
                expected_id,
                action,
                &reply,
                arguments
                    .get("apply")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ),
            "advice" => {
                let mut error = ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "this trade reply offers no advice option",
                    "Answer it with action accept or reject, or open View Offer with game_inbox_open_action to edit a counteroffer.",
                );
                error.details = Some(Box::new(json!({ "reply": reply })));
                Err(error)
            }
            _ => Err(read_only_reply_error(reply)),
        };
    }
    let (card, root, resolved_id) = match index {
        Some(index) => resolve_trade_for_index(index, expected_id)?,
        None => match trade_root()? {
            Some((card, root)) => (card, root, None),
            None => {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "no offer is open",
                    "Pass index, the inbox message offering a trade or a transfer for one of your players (game_inbox_list).",
                ));
            }
        },
    };
    let before = read_card(card, &root)?;
    let Some((response_value, labels)) = answer else {
        let mut reply = before;
        reply["next_step"] = json!(match card {
            Card::Trade if outgoing_action(&reply).is_some() => {
                "This is your own trade request, not another club's offer: call again with action shop and apply: true to shop the player to the other MLS clubs, who answer by inbox message."
            }
            Card::Trade => {
                "Call again with action accept or reject to answer, or advice to ask the Director of Football first."
            }
            Card::Transfer => {
                "Call again with apply: true and action accept or reject to answer, or counter with apply: false to shape other terms; the Director of Football's advice is already in advice and notes. When a club's reply to a counteroffer shows no accept on the card, call action accept with index or message_id (apply: false to preview, apply: true to accept via the inbox option)."
            }
        });
        return Ok(reply);
    };

    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let texts = card_texts(&root)?;
    let bound_label = crate::game::ui::speak_to_action_label(response_value)?;
    let button = action_texts(&texts).into_iter().find(|text| {
        plain(text).is_some_and(|shown| {
            bound_label
                .as_deref()
                .is_some_and(|want| shown.eq_ignore_ascii_case(want))
                || (bound_label.is_none() && action_starts_with(&shown, labels))
        })
    });
    let Some(button) = button else {
        if action == "accept" && card == Card::Transfer {
            if let Some(idx) = index {
                return accept_via_inbox_option(
                    idx,
                    expected_id,
                    resolved_id.as_deref(),
                    &before,
                    apply,
                );
            }
            let mut error = ToolError::invalid(
                format!("the offer shows no {action:?} action"),
                "Read the offer and pick one of its actions, or pass index or message_id if this is a counteroffer reply whose inbox message offers Accept.",
            );
            error.details = Some(Box::new(json!({ "actions": before["actions"] })));
            return Err(error);
        }
        let mut error = ToolError::invalid(
            format!("the offer shows no {action:?} action"),
            "Read the offer and pick one of its actions.",
        );
        error.details = Some(Box::new(json!({ "actions": before["actions"] })));
        return Err(error);
    };
    let pressed = plain(button);
    if (action == "accept" || action == "reject") && !apply {
        return Ok(json!({
            "applied": false,
            "dry_run": true,
            "via": "card",
            "action": action,
            "action_label": pressed,
            "pressed": Value::Null,
            "dialog": Value::Null,
            "offer": before,
            "closed": false,
            "next_step": format!(
                "Dry run: nothing was sent. Call game_trade_offer again with action {action} and apply: true to {} the offer.",
                if action == "accept" { "accept" } else { "reject" }
            ),
        }));
    }
    press(button)?;
    // Accept and reject end the card, which first redraws (its actions go) and then closes, live
    // 2026-12-01; the advice only adds a bubble and keeps it open.
    let last = action != "advice";
    let mut dialog = None;
    let waited = wait_tries("trade", "the offer answering", ANSWER_READS, || {
        if dialog.is_none() && panel_open(CONFIRM_DIALOG)? {
            dialog = Some(answer_dialog(true)?);
            return Ok(None);
        }
        if !panel_open(card.panel())? {
            return Ok(Some(true));
        }
        let now = card.parse(&card_texts(&root)?);
        let answered = now["advice"] != before["advice"] || now["actions"] != before["actions"];
        Ok((answered && !last).then_some(false))
    });
    let closed = match waited {
        Err(error) if last && error.code == Code::NotConfirmed => false,
        other => other?,
    };
    let mut reply = json!({
        "pressed": pressed,
        "dialog": dialog,
        "offer": before,
        "closed": closed,
    });
    if action == "accept" || action == "reject" {
        reply["applied"] = json!(true);
        reply["via"] = json!("card");
        reply["action"] = json!(action);
    }
    if closed {
        reply["next_step"] = json!(
            "The offer is answered: the other club's reply arrives in the inbox (game_advance, then game_inbox_list)."
        );
    } else if last {
        let now = card.parse(&card_texts(&root)?);
        reply["advice"] = now["advice"].clone();
        reply["actions"] = now["actions"].clone();
        reply["next_step"] = json!(
            "The answer was sent but the card is still open: check the message with game_inbox_list (responded) before answering again."
        );
    } else {
        let now = card.parse(&card_texts(&root)?);
        reply["advice"] = now["advice"].clone();
        reply["actions"] = now["actions"].clone();
        reply["next_step"] = json!(
            "The card answered and is still open: read its advice, then call again with action accept or reject."
        );
    }
    Ok(reply)
}

/// Whether one `inbox_options` record represents an Accept action: located by its bound
/// `RESPONSE_ACCEPT` (`"ngap"`, ADR 0012) or exact localized Accept label via `labels::is_label`
/// (ADR 0013), and never matching Reject, Negotiate, Advice, View Offer, or Interact with Board.
pub(super) fn is_inbox_accept_option(option: &Value) -> bool {
    if matches!(
        option["action_id"].as_i64(),
        Some(VIEW_OFFER_ACTION_ID | INTERACT_WITH_BOARD_ACTION_ID)
    ) {
        return false;
    }
    let response_value = option["response_value"].as_i64();
    if matches!(
        response_value,
        Some(RESPONSE_REJECT | RESPONSE_NEGOTIATE | RESPONSE_ADVICE)
    ) {
        return false;
    }
    if response_value == Some(RESPONSE_ACCEPT) {
        return true;
    }
    option["label"]
        .as_str()
        .is_some_and(|label| crate::game::labels::is_label(label, INBOX_ACCEPT))
}

/// Whether one `inbox_options` record represents a Reject action: never Accept, View Offer or
/// Interact with Board, and matched by the localized Reject label.
pub(super) fn is_inbox_reject_option(option: &Value) -> bool {
    if matches!(
        option["action_id"].as_i64(),
        Some(VIEW_OFFER_ACTION_ID | INTERACT_WITH_BOARD_ACTION_ID)
    ) {
        return false;
    }
    if option["response_value"].as_i64() == Some(RESPONSE_ACCEPT) {
        return false;
    }
    if option["response_value"].as_i64() == Some(RESPONSE_TRADE_REPLY_REJECT) {
        return true;
    }
    option["label"]
        .as_str()
        .is_some_and(|label| crate::game::labels::is_label(label, REJECT))
}

/// Whether an inbox option is safe to dispatch silently: enabled, simple, dispatchable and
/// without a navigation, popup or invalid response binding.
fn inbox_option_dispatchable(option: &Value) -> bool {
    option["disabled"] == json!(false)
        && option["dispatchable"] == json!(true)
        && option["simple"] == json!(true)
        && option["needs_navigation"] == json!(false)
        && option["needs_popup"] == json!(false)
        && option["response_id"]
            .as_i64()
            .is_some_and(|value| value >= 0)
        && option["response_value"]
            .as_i64()
            .is_some_and(|value| value >= 0)
}

/// Extract the unique, enabled, safely dispatchable Accept or Reject option from an
/// `inbox_options` reply for a trade reply message.
pub(super) fn inbox_reply_option_from(
    reply: &Value,
    expected_index: i64,
    action: &str,
    context: &Value,
) -> Result<(i64, String, Value), ToolError> {
    if reply["index"] != json!(expected_index)
        || reply["can_respond"] != json!(true)
        || reply["responded"] != json!(false)
        || !reply["note"].is_null()
    {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the trade reply message is not respondable or its options could not be verified",
            "Refresh the inbox (game_inbox_list) and verify the trade reply is still pending.",
        )
        .with_details(json!({ "reply": context, "inbox_options_reply": reply })));
    }
    let options = reply["options"].as_array().ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the trade reply message returned no options list",
            "Refresh the inbox (game_inbox_list) and inspect the message with game_inbox_options.",
        )
    })?;
    let matches: Vec<(usize, &Value)> = options
        .iter()
        .enumerate()
        .filter(|(_, option)| match action {
            "accept" => is_inbox_accept_option(option),
            "reject" => is_inbox_reject_option(option),
            _ => false,
        })
        .collect();
    match matches.as_slice() {
        [] => {
            let mut error = ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!("the trade reply offers no dispatchable {action:?} inbox option"),
                "Inspect the message with game_inbox_options; open View Offer with game_inbox_open_action to edit a counteroffer.",
            );
            error.details = Some(Box::new(json!({
                "reply": context,
                "inbox_options": options,
            })));
            Err(error)
        }
        [_, _, ..] => {
            let mut error = ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "the trade reply exposes more than one {action:?} option; refusing ambiguous answer"
                ),
                "Inspect the message options with game_inbox_options and choose explicitly.",
            );
            error.details = Some(Box::new(json!({
                "reply": context,
                "inbox_options": options,
            })));
            Err(error)
        }
        [(position, option)] => {
            let opt_idx = option["index"].as_i64().ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "the trade reply inbox option has no valid index",
                    "Refresh the inbox and inspect with game_inbox_options.",
                )
            })?;
            let label = option["label"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        "the trade reply inbox option has no label",
                        "Refresh the inbox and inspect with game_inbox_options.",
                    )
                })?;
            if usize::try_from(opt_idx).ok() != Some(*position)
                || options
                    .iter()
                    .filter(|o| o["index"] == json!(opt_idx))
                    .count()
                    != 1
                || !inbox_option_dispatchable(option)
            {
                let mut error = ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "the trade reply inbox option is disabled or not safely dispatchable",
                    "Inspect the trade reply and its inbox options with game_inbox_options before acting.",
                );
                error.details = Some(Box::new(json!({
                    "reply": context,
                    "option": option,
                })));
                return Err(error);
            }
            Ok((opt_idx, label.to_string(), (*option).clone()))
        }
    }
}

/// Answer a trade reply through its inbox option: preview unless `apply`, otherwise dispatch the
/// verified option and confirm `responded: true` by an independent inbox read.
pub(super) fn answer_trade_reply(
    index: i64,
    expected_id: Option<&str>,
    action: &str,
    reply: &Value,
    apply: bool,
) -> ToolResult {
    let (stable_id, _) = verify_pending_offer_message(index, expected_id)?;
    let options_reply = bridge::inbox_options(index, true)?;
    let (opt_idx, opt_label, opt_value) =
        inbox_reply_option_from(&options_reply, index, action, reply)?;
    if !apply {
        return Ok(json!({
            "applied": false,
            "dry_run": true,
            "via": "inbox_option",
            "action": action,
            "option_index": opt_idx,
            "option_label": opt_label,
            "pressed": Value::Null,
            "index": index,
            "message_id": stable_id,
            "dialog": Value::Null,
            "reply": reply,
            "closed": false,
            "next_step": format!(
                "Dry run: nothing was sent. Call game_trade_offer again with action {action}, the same message_id or index, and apply: true to dispatch the inbox option."
            ),
        }));
    }
    let (checked_id, _) = verify_pending_offer_message(index, Some(&stable_id))?;
    let checked_reply = bridge::inbox_options(index, true)?;
    let (checked_idx, checked_label, checked_opt) =
        inbox_reply_option_from(&checked_reply, index, action, reply)?;
    if checked_id != stable_id
        || checked_idx != opt_idx
        || checked_label != opt_label
        || checked_opt != opt_value
    {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the trade reply message or its inbox option changed before dispatch; nothing was sent",
            "Refresh the inbox (game_inbox_list) and retry with the current message_id.",
        )
        .with_details(json!({
            "index": index,
            "message_id": stable_id,
            "option_index": opt_idx,
            "option_label": opt_label,
        })));
    }
    let response = bridge::inbox_respond(index, opt_idx, true, true)?;
    let mut message = None;
    let responded = wait_tries(
        "trade",
        "the trade reply's inbox message reading as responded",
        MESSAGE_READS,
        || {
            message = crate::game::career::message_by_id(&stable_id)?;
            Ok(message
                .as_ref()
                .is_some_and(|m| m["responded"] == json!(true))
                .then_some(()))
        },
    );
    if let Err(error) = responded {
        return Err(not_confirmed(
            "trade",
            format!(
                "inbox {action} option {opt_label:?} was dispatched but {}",
                error.message.trim_start_matches("trade: ")
            ),
        )
        .with_details(json!({
            "via": "inbox_option",
            "action": action,
            "index": index,
            "message_id": stable_id,
            "option_index": opt_idx,
            "option_label": opt_label,
            "response": response,
            "message": message,
        })));
    }
    Ok(json!({
        "applied": true,
        "via": "inbox_option",
        "action": action,
        "pressed": opt_label,
        "option_index": opt_idx,
        "option_label": opt_label,
        "index": index,
        "message_id": stable_id,
        "dialog": Value::Null,
        "reply": reply,
        "closed": true,
        "response": response,
        "message": message,
        "next_step": if action == "accept" {
            "The trade reply was accepted via its inbox option and confirmed responded: the trade and any follow-up arrive in the inbox (game_advance, then game_inbox_list)."
        } else {
            "The trade reply was rejected via its inbox option and confirmed responded."
        },
    }))
}

/// Extract the unique, enabled, safely dispatchable Accept option from an `inbox_options` reply.
/// Fails closed if 0 or >1 accept options exist, or if any dispatch safety invariant fails.
pub(super) fn inbox_accept_option_from(
    reply: &Value,
    expected_index: i64,
    before: &Value,
) -> Result<(i64, String, Value), ToolError> {
    if reply["index"] != json!(expected_index)
        || reply["can_respond"] != json!(true)
        || reply["responded"] != json!(false)
        || !reply["note"].is_null()
    {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the inbox message is not respondable or its options could not be verified",
            "Refresh the inbox (game_inbox_list) and verify the offer is still pending.",
        )
        .with_details(json!({
            "actions": before["actions"],
            "inbox_options_reply": reply,
        })));
    }
    let options = reply["options"].as_array().ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the inbox message returned no options list",
            "Refresh the inbox (game_inbox_list) and inspect the message.",
        )
    })?;
    let matches: Vec<(usize, &Value)> = options
        .iter()
        .enumerate()
        .filter(|(_, option)| is_inbox_accept_option(option))
        .collect();
    match matches.as_slice() {
        [] => Err(ToolError::invalid(
            "the offer shows no \"accept\" action and the inbox message offers no accept option",
            "Read the offer and its inbox options; outgoing bid replies or non-acceptable offers cannot be accepted here.",
        )
        .with_details(json!({
            "actions": before["actions"],
            "inbox_options": options,
        }))),
        [_, _, ..] => Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the inbox message exposes more than one accept option; refusing ambiguous accept",
            "Inspect the message options with game_inbox_options and choose explicitly.",
        )
        .with_details(json!({
            "actions": before["actions"],
            "inbox_options": options,
        }))),
        [(position, option)] => {
            let opt_idx = option["index"].as_i64().ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "the inbox accept option has no valid index",
                    "Refresh the inbox and inspect with game_inbox_options.",
                )
            })?;
            let label = option["label"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        "the inbox accept option has no label",
                        "Refresh the inbox and inspect with game_inbox_options.",
                    )
                })?;
            if usize::try_from(opt_idx).ok() != Some(*position)
                || options
                    .iter()
                    .filter(|o| o["index"] == json!(opt_idx))
                    .count()
                    != 1
                || option["disabled"] != json!(false)
                || option["dispatchable"] != json!(true)
                || option["simple"] != json!(true)
                || option["needs_navigation"] != json!(false)
                || option["needs_popup"] != json!(false)
                || option["response_id"].as_i64().is_none_or(|v| v < 0)
                || option["response_value"].as_i64().is_none_or(|v| v < 0)
            {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "the inbox accept option is disabled or not safely dispatchable",
                    "Inspect the offer and its inbox options with game_inbox_options before acting.",
                )
                .with_details(json!({
                    "actions": before["actions"],
                    "option": option,
                })));
            }
            Ok((opt_idx, label.to_string(), (*option).clone()))
        }
    }
}

/// Verify that `index` in `inbox_list` uniquely names the expected pending offer message.
/// A partial list is accepted when it still contains that message: FM27 returns 58 of 75 rows
/// in the December fixture, while the target row's index and stable id are present and unique.
pub(super) fn verify_pending_offer_message(
    index: i64,
    expected_id: Option<&str>,
) -> Result<(String, Value), ToolError> {
    let list = bridge::inbox_list(false, false)?;
    let messages = list["messages"].as_array().ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the inbox list returned no messages array",
            "Refresh the inbox (game_inbox_list) and retry.",
        )
    })?;
    let mut matching = messages.iter().filter(|m| m["index"] == json!(index));
    let message = matching.next().ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the inbox no longer lists a message at index {index}"),
            "Refresh the inbox (game_inbox_list) and retry with the current message_id.",
        )
    })?;
    if matching.next().is_some() {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the inbox lists duplicate messages at index {index}"),
            "Refresh the inbox (game_inbox_list) and retry with message_id.",
        ));
    }
    let id = message["id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "the inbox message has no stable id; refusing to accept offer",
                "Refresh the inbox (game_inbox_list) and retry.",
            )
        })?;
    if messages.iter().filter(|m| m["id"] == json!(id)).count() != 1 {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the inbox message id is not unique; refusing to accept offer",
            "Refresh the inbox (game_inbox_list) and retry.",
        ));
    }
    if expected_id.is_some_and(|want| want != id) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the inbox message shifted before accepting the offer; nothing was sent",
            "Refresh the inbox (game_inbox_list) and retry with the current message_id.",
        )
        .with_details(json!({
            "index": index,
            "expected_message_id": expected_id,
            "actual_message_id": id,
        })));
    }
    if message["responded"] != json!(false) || message.get("can_respond") == Some(&json!(false)) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the inbox offer is already responded or no longer respondable; nothing was sent",
            "Refresh the inbox (game_inbox_list) to check its current status.",
        )
        .with_details(json!({
            "index": index,
            "message_id": id,
            "responded": message["responded"],
            "can_respond": message["can_respond"],
        })));
    }
    Ok((id.to_string(), message.clone()))
}

/// Fallback for `action: "accept"` on a counteroffer reply `TransferOfferTool` card that shows no
/// card-level Accept button: verify the exact inbox message and its unique enabled Accept option,
/// preview cleanly when `apply` is false, or close the card, re-verify stability, dispatch
/// `inbox_respond`, and confirm `responded: true` via independent `inbox_list` read-back.
fn accept_via_inbox_option(
    index: i64,
    expected_id: Option<&str>,
    resolved_id: Option<&str>,
    before: &Value,
    apply: bool,
) -> ToolResult {
    let want_id = expected_id.or(resolved_id);
    let (stable_id, _) = verify_pending_offer_message(index, want_id)?;
    let reply = bridge::inbox_options(index, true)?;
    let (opt_idx, opt_label, opt_value) = inbox_accept_option_from(&reply, index, before)?;
    if !apply {
        return Ok(json!({
            "applied": false,
            "dry_run": true,
            "via": "inbox_option",
            "option_index": opt_idx,
            "option_label": opt_label,
            "pressed": Value::Null,
            "index": index,
            "message_id": stable_id,
            "dialog": Value::Null,
            "offer": before,
            "closed": false,
            "next_step": "Dry run: the offer card shows no accept button, so accepting will dispatch the inbox message's accept option. Call game_trade_offer again with action accept, the same message_id or index, and apply: true to accept.",
        }));
    }

    if panel_open(OFFER_TOOL)? {
        leave_card(OFFER_TOOL)?;
    }

    // Re-verify the exact pending message and accept option right before index-based dispatch.
    let (checked_id, _) = verify_pending_offer_message(index, Some(&stable_id))?;
    let checked_reply = bridge::inbox_options(index, true)?;
    let (checked_idx, checked_label, checked_opt) =
        inbox_accept_option_from(&checked_reply, index, before)?;
    if checked_id != stable_id
        || checked_idx != opt_idx
        || checked_label != opt_label
        || checked_opt != opt_value
    {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the inbox offer message or its accept option changed before dispatch; nothing was sent",
            "Refresh the inbox (game_inbox_list) and retry with the current message_id.",
        )
        .with_details(json!({
            "index": index,
            "message_id": stable_id,
            "option_index": opt_idx,
            "option_label": opt_label,
        })));
    }

    let response = bridge::inbox_respond(index, opt_idx, true, true)?;
    let mut message = None;
    let responded = wait_tries(
        "trade",
        "the offer's inbox message reading as responded",
        MESSAGE_READS,
        || {
            message = crate::game::career::message_by_id(&stable_id)?;
            Ok(message
                .as_ref()
                .is_some_and(|m| m["responded"] == json!(true))
                .then_some(()))
        },
    );
    if let Err(error) = responded {
        return Err(not_confirmed(
            "trade",
            format!(
                "inbox accept option {opt_label:?} was dispatched but {}",
                error.message.trim_start_matches("trade: ")
            ),
        )
        .with_details(json!({
            "via": "inbox_option",
            "index": index,
            "message_id": stable_id,
            "option_index": opt_idx,
            "option_label": opt_label,
            "response": response,
            "message": message,
        })));
    }

    Ok(json!({
        "applied": true,
        "via": "inbox_option",
        "pressed": opt_label,
        "option_index": opt_idx,
        "option_label": opt_label,
        "index": index,
        "message_id": stable_id,
        "dialog": Value::Null,
        "offer": before,
        "closed": true,
        "response": response,
        "message": message,
        "next_step": "The offer was accepted via its inbox option and confirmed responded: the next step arrives in the inbox (game_advance, then game_inbox_list).",
    }))
}

/// The one action of the manager's own trade request (`TradeOfferTool` with no receiving club),
/// "Fomentar o negócio": `None` on another club's offer, which names a receiving club and offers
/// accept and reject.
pub(crate) fn outgoing_action(offer: &Value) -> Option<String> {
    if offer["kind"] != "trade" || !offer["receive"]["club"].is_null() {
        return None;
    }
    if offer["receive"]["items"]
        .as_array()
        .is_some_and(|items| !items.is_empty())
    {
        return None;
    }
    let actions: Vec<&str> = offer["actions"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let [only] = actions.as_slice() else {
        return None;
    };
    let answers = ANSWERS
        .iter()
        .any(|(_, _, labels)| action_starts_with(only, labels))
        || action_starts_with(only, NEGOTIATE);
    (!answers).then(|| (*only).to_string())
}

/// A request's minimum is not the Director of Football's recommendation or an incoming
/// allocation-money row. Bind to the caller's exact player and displayed label from a read.
#[derive(Clone, Copy)]
pub(super) struct TradeMinimum<'a> {
    pub(super) player: &'a str,
    pub(super) term: &'a str,
    pub(super) euros: i64,
}

fn minimum_spec(value: &Value) -> Result<TradeMinimum<'_>, ToolError> {
    let bad = || {
        ToolError::invalid(
            "minimum_value needs player, term and a nonnegative integer euros",
            "Copy the player and minimum-value row label from give.items on the open outgoing request.",
        )
    };
    let text = |key: &str| value[key].as_str().map(str::trim).filter(|s| !s.is_empty());
    Ok(TradeMinimum {
        player: text("player").ok_or_else(bad)?,
        term: text("term").ok_or_else(bad)?,
        euros: value["euros"]
            .as_i64()
            .filter(|n| *n >= 0)
            .ok_or_else(bad)?,
    })
}

pub(super) fn minimum_row(texts: &[Element], want: TradeMinimum<'_>) -> Option<(String, i64)> {
    let card = parse_trade_offer(texts);
    outgoing_action(&card)?;
    let [player, minimum] = card["give"]["items"].as_array()?.as_slice() else {
        return None;
    };
    if player["value"].as_str()? != want.player || minimum["kind"].as_str()? != want.term {
        return None;
    }
    let display = minimum["value"].as_str()?;
    if !display.contains('€') {
        return None;
    }
    let amount = parse_money(display)?;
    let mut labels = texts
        .iter()
        .filter(|el| el.shown && named(el, ITEM_KIND) && plain(el).as_deref() == Some(want.term));
    let label = labels.next()?;
    if labels.next().is_some() {
        return None;
    }
    // A recommendation elsewhere on the card can display the very same amount.
    // Only the amount following this item's label, before another item/section, belongs to it.
    let mut values = texts
        .iter()
        .skip_while(|el| el.path != label.path)
        .skip(1)
        .take_while(|el| {
            !named(el, ITEM_KIND)
                && !named(el, OFFERED)
                && !named(el, RECEIVED)
                && !SECTION_ENDS.iter().any(|name| named(el, name))
        })
        .filter(|el| el.shown && el.under("combobox") && plain(el).as_deref() == Some(display));
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let row = common_prefix([label.path.as_str(), value.path.as_str()].into_iter());
    let prefix = format!("{row}/");
    // A common *card* or section root would risk changing another amount.
    if row.is_empty()
        || texts.iter().any(|el| {
            el.shown
                && el.path.starts_with(&prefix)
                && el.path != label.path
                && (named(el, ITEM_KIND)
                    || named(el, OFFERED)
                    || named(el, RECEIVED)
                    || SECTION_ENDS.iter().any(|name| named(el, name)))
        })
    {
        return None;
    }
    Some((row, amount))
}

// A truncated search cannot prove that a second field/row is absent.
fn minimum_elements(root: &str, ty: &str) -> Result<Vec<Element>, ToolError> {
    let reply = bridge::ui_find(serde_json::Map::from_iter([
        ("under".into(), json!(root)),
        ("type".into(), json!(ty)),
        ("limit".into(), json!(FIND_LIMIT)),
    ]))?;
    let items = reply["matches"]
        .as_array()
        .filter(|_| reply["complete"] == true)
        .ok_or_else(|| not_confirmed("trade minimum", "incomplete card scan; request not sent"))?;
    Ok(items.iter().map(Element::parse).collect())
}

fn minimum_texts(root: &str) -> Result<Vec<Element>, ToolError> {
    Ok(minimum_elements(root, "SIText")?
        .into_iter()
        .filter(|el| el.shown)
        .collect())
}

pub(super) fn set_minimum(
    root: &str,
    texts: &[Element],
    want: TradeMinimum<'_>,
) -> Result<Vec<Element>, ToolError> {
    let no_row = || {
        not_confirmed(
            "trade minimum",
            "the outgoing player's unique euro minimum row and editable field could not be identified; request not sent",
        )
    };
    let (row, _) = minimum_row(texts, want).ok_or_else(no_row)?;
    let fields = minimum_elements(&row, MONEY_FIELD)?;
    let [field] = fields.as_slice() else {
        return Err(no_row());
    };
    if !field.enabled || !field.path.starts_with(&format!("{row}/")) {
        return Err(no_row());
    }
    // A compact display alone (e.g. €1.2M) does not prove that the exact integer was set.
    let receipt = bridge::ui_set_value(&field.path, json!(want.euros))?;
    if receipt["value"].as_i64() != Some(want.euros)
        || receipt["path"] != field.path
        || receipt["field"] != "FMCombobox"
    {
        return Err(not_confirmed(
            "trade minimum",
            "the editable field did not acknowledge the exact euro minimum; request not sent, inspect the open draft",
        ));
    }
    wait_tries(
        "trade minimum",
        "the exact euro minimum on the same player's request; request not sent, inspect the open draft before retrying",
        READ_BACK_TRIES,
        || {
            let fresh = minimum_texts(root)?;
            Ok(minimum_row(&fresh, want)
                .filter(|(_, now)| *now == want.euros)
                .map(|_| fresh))
        },
    )
}

/// Shop the player on the open trade request to the other MLS clubs, then wait for the card to
/// close (answering a confirmation if one opens).
fn shop(arguments: &Value) -> ToolResult {
    if arguments.get("fee").is_some() {
        return Err(ToolError::invalid(
            "fee is a counteroffer argument; it will not set an MLS minimum",
            "Pass minimum_value with the player, minimum-value term label, and euros.",
        ));
    }
    let minimum = arguments
        .get("minimum_value")
        .map(minimum_spec)
        .transpose()?;
    let not_open = || {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "no trade request is open",
            "Open it from the player's report with game_player_action, path [\"Transferência\", \"Pedir para trocar para outras equipas da MLS\"] (an MLS career only), apply: true.",
        )
    };
    let Some((Card::Trade, root)) = trade_root()? else {
        return Err(not_open());
    };
    let initial = if minimum.is_some() {
        minimum_texts(&root)?
    } else {
        card_texts(&root)?
    };
    let texts = match minimum {
        Some(want) => {
            let bound = crate::game::ui::speak_to_action_label(RESPONSE_SHOP)?;
            if bound.is_none() || outgoing_action(&parse_trade_offer(&initial)) != bound {
                return Err(not_confirmed(
                    "trade minimum",
                    "the open card has no verified outgoing MLS request action; request not sent",
                ));
            }
            set_minimum(&root, &initial, want)?
        }
        None => initial,
    };
    let before = parse_trade_offer(&texts);
    let Some(label) = outgoing_action(&before) else {
        let mut error = ToolError::invalid(
            "the open trade card is another club's offer, not your trade request",
            "Answer it with action accept, reject or advice.",
        );
        error.details = Some(Box::new(json!({ "offer": before })));
        return Err(error);
    };
    // The action bound to "ngpp" when the bridge reads bindings; else the card's one action.
    let label = crate::game::ui::speak_to_action_label(RESPONSE_SHOP)?.unwrap_or(label);
    let button = action_texts(&texts)
        .into_iter()
        .find(|text| plain(text).is_some_and(|shown| shown.eq_ignore_ascii_case(&label)))
        .ok_or_else(not_open)?;
    press(button)?;
    let mut dialog = None;
    let closed = match wait_tries("trade", "the trade request closing", ANSWER_READS, || {
        if dialog.is_none() && panel_open(CONFIRM_DIALOG)? {
            dialog = Some(answer_dialog(true)?);
            return Ok(None);
        }
        Ok((!panel_open(TRADE_TOOL)?).then_some(true))
    }) {
        Err(error) if error.code == Code::NotConfirmed => false,
        other => other?,
    };
    Ok(json!({
        "pressed": label,
        "dialog": dialog,
        "request": before,
        "closed": closed,
        "next_step": if closed {
            "The player is shopped to the other MLS clubs; interested clubs answer within days with \"propose trade\" inbox messages (game_advance, then game_inbox_list). On FM27 these replies are dynamic-card news messages (action 71, DynamicCardId 424) whose Trade Details attachment shows the offer and player; read one with game_trade_offer message_id (or game_inbox_view) and answer it with action accept or reject, or open View Offer to edit a counteroffer in TradeOfferTool."
        } else {
            "The request was pressed but the card is still open: read it with game_trade_offer before pressing again."
        },
    }))
}

/// What a counteroffer call asks for, read before the card opens.
#[derive(Debug, PartialEq)]
pub(crate) struct CounterRequest {
    pub(crate) index: i64,
    pub(crate) submit: bool,
    pub(crate) suggestion: bool,
    pub(crate) fee: Option<i64>,
}

/// Read a counteroffer's arguments. `submit` has no default: a counteroffer cannot be taken back.
pub(crate) fn counter_request(arguments: &Value) -> Result<CounterRequest, ToolError> {
    let (index, _) = offer_index(arguments)?;
    let index = index.ok_or_else(|| {
        ToolError::invalid(
            "a counteroffer needs the inbox message holding the offer",
            "Pass index (game_inbox_list): the counteroffer is checked on that message once sent.",
        )
    })?;
    let submit = arguments
        .get("submit")
        .and_then(Value::as_bool)
        .ok_or_else(|| {
            ToolError::invalid(
                "a counteroffer needs submit",
                "Pass apply: false to shape the terms and read them back with nothing sent, or apply: true to send them.",
            )
        })?;
    let suggestion = arguments
        .get("use_suggestion")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let fee = match arguments.get("fee") {
        None | Some(Value::Null) => None,
        Some(fee) => Some(fee.as_i64().filter(|fee| *fee >= 0).ok_or_else(|| {
            ToolError::invalid(
                "fee must be a whole number of euros, not negative",
                "Pass the fee in euros.",
            )
        })?),
    };
    if fee.is_some() && suggestion {
        return Err(ToolError::invalid(
            "fee and use_suggestion exclude each other",
            "Pass a fee, or use_suggestion to take the Director of Football's terms.",
        ));
    }
    Ok(CounterRequest {
        index,
        submit,
        suggestion,
        fee,
    })
}

/// Whether an inbox message (as `message_at` reads it) is the offer an open card shows: it names
/// the card's player and club, has an id, and still waits for an answer.
pub(crate) fn message_names_offer(message: &Value, player: &str, club: &str) -> bool {
    let names = |part: &str| {
        !part.is_empty()
            && [&message["title"], &message["body"]]
                .iter()
                .any(|text| text.as_str().is_some_and(|text| text.contains(part)))
    };
    message["id"].as_str().is_some_and(|id| !id.is_empty())
        && message["responded"] != json!(true)
        && names(player)
        && names(club)
}

/// The labels of the card's actions, in screen order.
fn action_labels(root: &str) -> Result<Vec<String>, ToolError> {
    Ok(action_texts(&card_texts(root)?)
        .into_iter()
        .filter_map(plain)
        .collect())
}

/// Undo this call's edits and keep the card open, then report `error`; when the undo fails too,
/// its error comes first, since the card then still holds the edits.
fn undo_counter(before: &Value, error: ToolError) -> ToolError {
    match offer_terms::restore(before) {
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

/// Press the Director of Football's suggestion, located by its bound `ActionResponseValue`
/// (`RESPONSE_DOF_SUGGESTION`, `"nDOF"`, #96) with a label fallback for older bridges.
fn press_suggestion(root: &str) -> Result<String, ToolError> {
    let texts = card_texts(root)?;
    let actions = action_texts(&texts);
    let bound_label = crate::game::ui::speak_to_action_label(RESPONSE_DOF_SUGGESTION)?;
    let button = actions
        .iter()
        .find(|text| {
            plain(text).is_some_and(|label| {
                bound_label
                    .as_deref()
                    .is_some_and(|want| label.eq_ignore_ascii_case(want))
                    || (bound_label.is_none() && is_suggestion(&label))
            })
        })
        .ok_or_else(|| {
            let labels: Vec<String> = actions.iter().copied().filter_map(plain).collect();
            ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "the offer card shows no suggestion from the Director of Football",
                "Leave use_suggestion out and name the terms; the card drops the suggestion once its terms hold it.",
            )
            .with_details(json!({ "actions": labels }))
        })?;
    let label = plain(button);
    press(button)?;
    pause();
    Ok(label.unwrap_or_default())
}

/// What a counteroffer set on the card, each as read back.
struct Countered {
    used_suggestion: Option<String>,
    fee_set: Option<Value>,
    terms_set: Vec<Value>,
}

fn shape_counter(
    root: &str,
    request: &CounterRequest,
    requests: &[offer_terms::TermRequest],
) -> Result<Countered, ToolError> {
    let used_suggestion = if request.suggestion {
        Some(press_suggestion(root)?)
    } else {
        None
    };
    let fee_set = match request.fee {
        Some(fee) => Some(set_money(root, fee)?),
        None => None,
    };
    let mut terms_set = Vec::new();
    for term in requests {
        let mut set = offer_terms::apply(term)?;
        set["section"] = json!(term.section.key());
        terms_set.push(set);
    }
    Ok(Countered {
        used_suggestion,
        fee_set,
        terms_set,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TradeSide {
    Give,
    Receive,
}

impl TradeSide {
    fn key(self) -> &'static str {
        match self {
            TradeSide::Give => "give",
            TradeSide::Receive => "receive",
        }
    }

    fn frame(self) -> &'static str {
        match self {
            TradeSide::Give => TRADE_OFFERED_FRAME,
            TradeSide::Receive => TRADE_RECEIVED_FRAME,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct TradeItemRequest {
    side: TradeSide,
    kind: String,
    value: Option<String>,
    euros: Option<i64>,
    remove: bool,
}

fn trade_same_label(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Read the trade counter's `give` and `receive` item edits. Every entry names the asset kind as
/// the card's Add menu shows it; a dropdown asset gives `value` (the row's option label) and a
/// money asset (General Allocation Money) gives `euros`. `remove: true` drops an existing row of
/// that kind, optionally narrowed by `value` or `euros`.
fn parse_trade_items(arguments: &Value) -> Result<Vec<TradeItemRequest>, ToolError> {
    let mut items = Vec::new();
    for (key, side) in [("give", TradeSide::Give), ("receive", TradeSide::Receive)] {
        let Some(list) = arguments.get(key).filter(|value| !value.is_null()) else {
            continue;
        };
        let list = list.as_array().ok_or_else(|| {
            ToolError::invalid(
                format!("{key} must be an array"),
                format!("Pass {key} as [{{\"kind\": …, \"value\": …}}] or [{{\"kind\": …, \"euros\": …}}]."),
            )
        })?;
        for (position, item) in list.iter().enumerate() {
            let where_ = format!("{key}[{position}]");
            if !item.is_object() {
                return Err(ToolError::invalid(
                    format!("{where_} must be an object"),
                    "Pass each item as {\"kind\": …, \"value\": …} or {\"kind\": …, \"euros\": …}.",
                ));
            }
            let kind = item
                .get("kind")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|kind| !kind.is_empty())
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!("{where_} needs kind"),
                        "Pass kind as the Add menu's asset label, for example \"Player\" or \"General Allocation Money\".",
                    )
                })?
                .to_string();
            let remove = match item.get("remove").filter(|value| !value.is_null()) {
                None => false,
                Some(value) => value.as_bool().ok_or_else(|| {
                    ToolError::invalid(
                        format!("{where_}.remove must be true or false"),
                        "Pass remove true to drop an existing item.",
                    )
                })?,
            };
            let value = match item.get("value").filter(|value| !value.is_null()) {
                None => None,
                Some(value) => Some(
                    value
                        .as_str()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(str::to_string)
                        .ok_or_else(|| {
                            ToolError::invalid(
                                format!("{where_}.value must be a non-empty label"),
                                "Pass value exactly as the row's dropdown lists it.",
                            )
                        })?,
                ),
            };
            let euros = match item.get("euros").filter(|value| !value.is_null()) {
                None => None,
                Some(value) => {
                    Some(value.as_i64().filter(|euros| *euros >= 0).ok_or_else(|| {
                        ToolError::invalid(
                            format!("{where_}.euros must be a whole number of euros, not negative"),
                            "Pass the amount in euros.",
                        )
                    })?)
                }
            };
            if value.is_some() && euros.is_some() {
                return Err(ToolError::invalid(
                    format!("{where_} sets both value and euros"),
                    "Pass value for a dropdown asset or euros for General Allocation Money.",
                ));
            }
            if !remove && value.is_none() && euros.is_none() {
                return Err(ToolError::invalid(
                    format!("{where_} needs value or euros"),
                    "Pass value for a dropdown asset, or euros for General Allocation Money.",
                ));
            }
            items.push(TradeItemRequest {
                side,
                kind,
                value,
                euros,
                remove,
            });
        }
    }
    if items.is_empty() {
        return Err(ToolError::invalid(
            "a trade counteroffer changes at least one item",
            "Pass give and/or receive items, for example give: [{\"kind\": \"Player\", \"value\": \"Felipe Andrade\"}].",
        ));
    }
    Ok(items)
}

/// One asset row in the trade builder, read from its kind label and its dropdown or money field.
#[derive(Clone, Debug)]
struct TradeRowInfo {
    element: Element,
    side: TradeSide,
    kind: String,
    value: Option<String>,
    euros: Option<i64>,
    dropdown: Option<Element>,
    money_field: Option<Element>,
    remove_button: Option<Element>,
}

fn trade_rows(root: &str) -> Result<Vec<TradeRowInfo>, ToolError> {
    let rows = shown(json!({ "name": TRADE_ROW, "under": root, "limit": 200 }))?;
    let mut out = Vec::new();
    for element in rows {
        if !named(&element, TRADE_ROW) {
            continue;
        }
        let side = if element.under(TRADE_OFFERED_LIST) {
            TradeSide::Give
        } else if element.under(TRADE_RECEIVED_LIST) {
            TradeSide::Receive
        } else {
            continue;
        };
        let texts = texts_under(&element.path)?;
        let Some(kind) = texts
            .iter()
            .filter(|text| named(text, TRADE_ROW_TYPE))
            .find_map(plain)
        else {
            continue;
        };
        let dropdown = find(json!({
            "type": "SIDropdown",
            "name": TRADE_ROW_DROPDOWN,
            "under": element.path
        }))?
        .into_iter()
        .find(|dropdown| dropdown.shown && dropdown.enabled);
        let value = match &dropdown {
            Some(dropdown) => texts
                .iter()
                .filter(|text| text.path.starts_with(&format!("{}/", dropdown.path)))
                .find_map(plain),
            None => None,
        };
        let money_field = find(json!({
            "type": MONEY_FIELD,
            "under": element.path
        }))?
        .into_iter()
        .find(|field| field.enabled);
        let euros = if money_field.is_some() {
            texts
                .iter()
                .filter(|text| {
                    text.classes
                        .iter()
                        .any(|class| class == TRADE_AMOUNT_PREVIEW)
                })
                .find_map(plain)
                .and_then(|text| parse_money(&text))
                .or_else(|| {
                    texts
                        .iter()
                        .filter_map(plain)
                        .find_map(|text| parse_money(&text))
                })
        } else {
            None
        };
        let remove_button = find(json!({
            "type": "SIButton",
            "name": TRADE_REMOVE_BUTTON,
            "under": element.path
        }))?
        .into_iter()
        .find(|button| button.shown && button.enabled);
        out.push(TradeRowInfo {
            element,
            side,
            kind,
            value,
            euros,
            dropdown,
            money_field,
            remove_button,
        });
    }
    Ok(out)
}

fn trade_items_snapshot(root: &str) -> Result<Value, ToolError> {
    let card = parse_trade_offer(&card_texts(root)?);
    Ok(json!({ "give": card["give"], "receive": card["receive"] }))
}

fn trade_menu_open() -> Result<bool, ToolError> {
    Ok(find(json!({ "name": MENU, "limit": 5 }))?
        .into_iter()
        .any(|menu| menu.shown && menu.children > 0))
}

fn trade_add_dropdown(root: &str, side: TradeSide) -> Result<Element, ToolError> {
    let frame = side.frame();
    find(json!({
        "type": "SIDropdown",
        "name": TRADE_ADD_DROPDOWN,
        "under": root,
        "limit": 20
    }))?
    .into_iter()
    .find(|dropdown| dropdown.shown && dropdown.enabled && dropdown.under(frame))
    .ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the trade builder shows no enabled Add menu for {}",
                side.key()
            ),
            "Read the trade builder again; the card may not be editable.",
        )
    })
}

fn trade_undo_button(root: &str) -> Result<Option<Element>, ToolError> {
    Ok(find(json!({
        "type": "SIButton",
        "name": TRADE_UNDO_BUTTON,
        "under": root,
        "limit": 100
    }))?
    .into_iter()
    .find(|button| button.shown && button.under(TRADE_UNDO_SWITCH)))
}

fn trade_restore(root: &str, before: &Value) -> Result<u32, ToolError> {
    let mut presses = 0;
    loop {
        let now = trade_items_snapshot(root)?;
        if &now == before {
            return Ok(presses);
        }
        let button = trade_undo_button(root)?;
        if button.as_ref().is_none_or(|button| !button.enabled) || presses >= TRADE_UNWIND_TRIES {
            return Err(ToolError::new(
                Code::NotConfirmed,
                Backend::GameBridge,
                "the trade builder's edits could not be undone to what they were",
                "The card still holds edited items; reopen it and check its items before sending.",
            )
            .with_details(json!({
                "before": before,
                "now": now,
                "undone": presses,
            })));
        }
        let button = button.expect("checked above");
        press(&button)?;
        presses += 1;
        pause();
    }
}

fn undo_trade_counter(root: &str, before: &Value, error: ToolError) -> ToolError {
    match trade_restore(root, before) {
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

fn trade_row_at(root: &str, path: &str) -> Result<Option<TradeRowInfo>, ToolError> {
    Ok(trade_rows(root)?
        .into_iter()
        .find(|row| row.element.path == path))
}

fn set_trade_row_option(root: &str, row: &TradeRowInfo, wanted: &str) -> Result<(), ToolError> {
    let Some(dropdown) = row.dropdown.as_ref() else {
        return Err(ToolError::invalid(
            format!("the trade item {:?} takes no option value", row.kind),
            "Pass euros for a money item such as General Allocation Money.",
        ));
    };
    press(dropdown)?;
    let entries = offer_terms::menu_entries("trade counter")?;
    let labels: Vec<String> = entries.iter().filter_map(plain).collect();
    let Some(at) = labels
        .iter()
        .position(|label| trade_same_label(label, wanted))
    else {
        offer_terms::close_dropdown("trade counter", dropdown)?;
        return Err(crate::game::ui::invalid_choice(
            &format!("{} item", row.kind),
            wanted,
            &labels,
        ));
    };
    if !entries[at].enabled {
        offer_terms::close_dropdown("trade counter", dropdown)?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the trade item {:?} cannot be set to {wanted:?}: that option is disabled",
                row.kind
            ),
            "The game greys out options already used or not available in this deal; pick another.",
        )
        .with_details(json!({ "options": labels })));
    }
    press(&entries[at])?;
    wait_for("trade counter", "the row showing the chosen option", || {
        Ok(trade_row_at(root, &row.element.path)?
            .filter(|row| {
                row.value
                    .as_deref()
                    .is_some_and(|value| trade_same_label(value, wanted))
            })
            .map(|_| ()))
    })?;
    Ok(())
}

fn set_trade_row_amount(root: &str, row: &TradeRowInfo, euros: i64) -> Result<(), ToolError> {
    let Some(field) = row.money_field.as_ref() else {
        return Err(ToolError::invalid(
            format!("the trade item {:?} takes no euro amount", row.kind),
            "Pass value for a dropdown item such as a player or draft allocation.",
        ));
    };
    let before: Vec<i64> = row.euros.into_iter().collect();
    bridge::ui_set_value(&field.path, json!(euros))?;
    wait_for("trade counter", "the amount showing on the row", || {
        Ok(trade_row_at(root, &row.element.path)?
            .filter(|row| {
                row.euros
                    .is_some_and(|shown| shows_set(shown, euros, &before))
            })
            .map(|_| ()))
    })?;
    Ok(())
}

fn add_trade_item(root: &str, request: &TradeItemRequest) -> Result<Value, ToolError> {
    let before_rows = trade_rows(root)?;
    let opener = trade_add_dropdown(root, request.side)?;
    press(&opener)?;
    let entries = offer_terms::menu_entries("trade counter")?;
    let labels: Vec<String> = entries.iter().filter_map(plain).collect();
    let Some(at) = labels
        .iter()
        .position(|label| trade_same_label(label, &request.kind))
    else {
        offer_terms::close_dropdown("trade counter", &opener)?;
        return Err(crate::game::ui::invalid_choice(
            &format!("{} item kind", request.side.key()),
            &request.kind,
            &labels,
        ));
    };
    if !entries[at].enabled {
        offer_terms::close_dropdown("trade counter", &opener)?;
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the {} Add menu greys out {:?}",
                request.side.key(),
                request.kind
            ),
            "The game does not allow that asset in this trade now; leave it out.",
        )
        .with_details(json!({ "kinds": labels })));
    }
    let before_paths: Vec<String> = before_rows
        .iter()
        .map(|row| row.element.path.clone())
        .collect();
    press(&entries[at])?;
    let row = wait_for("trade counter", "the added trade item row", || {
        Ok(trade_rows(root)?.into_iter().find(|row| {
            row.side == request.side
                && !before_paths.contains(&row.element.path)
                && trade_same_label(&row.kind, &request.kind)
        }))
    })?;
    if trade_menu_open()? {
        offer_terms::close_dropdown("trade counter", &opener)?;
    }
    if let Some(wanted) = &request.value
        && !row
            .value
            .as_deref()
            .is_some_and(|value| trade_same_label(value, wanted))
    {
        set_trade_row_option(root, &row, wanted)?;
    }
    if let Some(euros) = request.euros {
        set_trade_row_amount(root, &row, euros)?;
    }
    let now = trade_row_at(root, &row.element.path)?
        .ok_or_else(|| not_confirmed("trade counter", "the edited trade item row went away"))?;
    Ok(json!({
        "kind": now.kind,
        "value": now.value,
        "euros": now.euros,
    }))
}

fn remove_trade_item(root: &str, request: &TradeItemRequest) -> Result<Value, ToolError> {
    let rows: Vec<TradeRowInfo> = trade_rows(root)?
        .into_iter()
        .filter(|row| row.side == request.side && trade_same_label(&row.kind, &request.kind))
        .filter(|row| match &request.value {
            Some(wanted) => row
                .value
                .as_deref()
                .is_some_and(|value| trade_same_label(value, wanted)),
            None => true,
        })
        .filter(|row| match request.euros {
            Some(wanted) => row.euros.is_some_and(|shown| shows_set(shown, wanted, &[])),
            None => true,
        })
        .collect();
    let listed: Vec<Value> = rows
        .iter()
        .map(|row| json!({ "kind": row.kind, "value": row.value, "euros": row.euros }))
        .collect();
    let row = match rows.as_slice() {
        [] => {
            return Err(ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!(
                    "the {} side holds no {:?} item to remove",
                    request.side.key(),
                    request.kind
                ),
                "Read the trade builder to see the items it holds.",
            )
            .with_details(json!({ "items": listed })));
        }
        [row] => row.clone(),
        _ if request.value.is_none() && request.euros.is_none() => {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "the {} side holds {} {:?} items; which to remove is ambiguous",
                    request.side.key(),
                    rows.len(),
                    request.kind
                ),
                "Pass value (or euros) to choose the row to remove.",
            )
            .with_details(json!({ "items": listed })));
        }
        _ => {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "more than one {} {:?} item matches the removal",
                    request.side.key(),
                    request.kind
                ),
                "Pass a more specific value or euros.",
            )
            .with_details(json!({ "items": listed })));
        }
    };
    let button = row.remove_button.clone().ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the {:?} item shows no enabled remove button", row.kind),
            "The game does not allow removing this item now.",
        )
    })?;
    press(&button)?;
    wait_for(
        "trade counter",
        "the removed trade item disappearing",
        || {
            Ok(trade_row_at(root, &row.element.path)?
                .is_none()
                .then_some(()))
        },
    )?;
    Ok(json!({ "kind": row.kind, "value": row.value, "euros": row.euros }))
}

fn apply_trade_item(root: &str, request: &TradeItemRequest) -> Result<Value, ToolError> {
    if request.remove {
        remove_trade_item(root, request)
    } else {
        add_trade_item(root, request)
    }
}

fn open_reply_builder(index: i64, reply: &Value) -> Result<String, ToolError> {
    let options = reply["options"].as_array().cloned().unwrap_or_default();
    let view_label = options
        .iter()
        .find_map(|option| {
            let label = option["label"].as_str()?;
            let navigates = option["needs_navigation"] == json!(true);
            (navigates && crate::game::labels::is_label(label, VIEW_ACTION))
                .then(|| label.to_string())
        })
        .or_else(|| {
            options.iter().find_map(|option| {
                (option["needs_navigation"] == json!(true) && option["disabled"] != json!(true))
                    .then(|| option["label"].as_str().map(str::to_string))
                    .flatten()
            })
        })
        .ok_or_else(|| {
            ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "this trade reply offers no View Offer action to open the counteroffer builder",
                "Read the trade reply's options with game_trade_offer action read.",
            )
            .with_details(json!({ "options": options }))
        })?;
    if panel_open(TRADE_TOOL)? {
        leave_card(TRADE_TOOL)?;
    }
    let opened = crate::game::career::inbox_open_action(&json!({
        "index": index,
        "action": view_label,
        "dialog_accept": true,
    }))?;
    if !panel_open(TRADE_TOOL)? {
        return Err(not_confirmed(
            "trade counter",
            format!("pressing {view_label:?} did not open TradeOfferTool"),
        )
        .with_details(opened));
    }
    pause();
    let root = panel_root(TRADE_TOOL)?.ok_or_else(|| {
        not_confirmed("trade counter", "TradeOfferTool is open but shows no panel")
    })?;
    Ok(root)
}

/// `game_trade_offer` with action counter on a dynamic-card trade reply: open View Offer, edit
/// the builder's `give`/`receive` items, read them back, undo the edits on a dry run, or press
/// Make Offer and verify the reply message reads responded.
fn counter_trade_reply(
    index: i64,
    expected_id: Option<&str>,
    reply: &Value,
    request: &CounterRequest,
    arguments: &Value,
) -> ToolResult {
    if request.fee.is_some() || request.suggestion {
        return Err(ToolError::invalid(
            "fee and use_suggestion apply to cash or loan offers only",
            "A trade counteroffer changes give/receive items: pass give and/or receive.",
        ));
    }
    let items = parse_trade_items(arguments)?;
    let apply = request.submit;
    let (stable_id, _) = verify_pending_offer_message(index, expected_id)?;
    let root = open_reply_builder(index, reply)?;
    let before_card = parse_trade_offer(&card_texts(&root)?);
    let before = json!({ "give": before_card["give"], "receive": before_card["receive"] });
    let mut items_set = Vec::new();
    for item in &items {
        match apply_trade_item(&root, item) {
            Ok(read) => items_set.push(json!({
                "side": item.side.key(),
                "kind": item.kind,
                "removed": item.remove,
                "item": read,
            })),
            Err(error) => return Err(undo_trade_counter(&root, &before, error)),
        }
    }
    pause();
    let after_card = parse_trade_offer(&card_texts(&root)?);
    let after = json!({ "give": after_card["give"], "receive": after_card["receive"] });
    if after == before {
        let error = ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the edits leave the trade offer's items as they were, so nothing can be sent",
            "Change a give/receive item to something else, or answer the reply with accept or reject.",
        );
        return Err(undo_trade_counter(&root, &before, error));
    }
    let texts = card_texts(&root)?;
    let action_els = action_texts(&texts);
    let actions: Vec<String> = action_els.iter().copied().filter_map(plain).collect();
    let bound_send = crate::game::ui::speak_to_action_label(RESPONSE_TRADE_MAKE_OFFER)?;
    let send = action_els
        .iter()
        .copied()
        .find(|action| {
            plain(action).is_some_and(|label| {
                bound_send
                    .as_deref()
                    .is_some_and(|want| label.eq_ignore_ascii_case(want))
                    || (bound_send.is_none()
                        && crate::game::labels::is_label(&label, &TRADE_SEND_ACTION))
            })
        })
        .or_else(|| action_els.last().copied())
        .cloned();
    let Some(send) = send else {
        let error = ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the trade builder shows no Make Offer action after the edits",
            "The edits may not make a valid offer; read the builder's actions and terms.",
        )
        .with_details(json!({ "actions": actions }));
        return Err(undo_trade_counter(&root, &before, error));
    };
    let pressed = plain(&send);
    let mut answer = json!({
        "kind": "trade",
        "via": "trade_builder",
        "club": reply["from_club"],
        "offer": before_card,
        "give": after_card["give"],
        "receive": after_card["receive"],
        "items_set": items_set,
        "actions": actions,
        "submitted": false,
    });
    if !apply {
        let undone = trade_restore(&root, &before)?;
        let now = parse_trade_offer(&card_texts(&root)?);
        answer["dry_run"] = json!(true);
        answer["applied"] = json!(false);
        answer["undone"] = json!(undone);
        answer["actions_restored"] = json!(now["actions"]);
        answer["next_step"] = json!(
            "Dry run: nothing was sent. The edits were undone to the items the builder held before; call again with apply: true to send the counteroffer."
        );
        return Ok(answer);
    }
    let before_answer = json!({
        "says": before_card["advice"],
        "actions": before_card["actions"],
    });
    press(&send)?;
    let (dialog, says, answered) = await_answer(TRADE_TOOL, &root, &before_answer)?;
    let (closed, stage_actions) = match answered {
        Answer::Closed => (true, Value::Null),
        Answer::Stage(actions) => (false, json!(actions)),
    };
    if !closed && stage_actions.is_null() {
        return Err(not_confirmed(
            "trade counter",
            "Make Offer was pressed but the trade builder neither closed nor moved to another stage",
        )
        .with_details(json!({
            "pressed": pressed,
            "dialog": dialog,
            "says": says,
            "card_open": panel_open(TRADE_TOOL).unwrap_or(true),
        })));
    }
    // The card answers "A trade offer has been made to <club>." and closes; on FM27 the original
    // dynamic-card reply stays in the inbox, so its `responded` flag is read but not required.
    let message = crate::game::career::message_by_id(&stable_id)?;
    answer["submitted"] = json!(true);
    answer["applied"] = json!(true);
    answer["pressed"] = json!(pressed);
    answer["dialog"] = json!(dialog);
    answer["says"] = says;
    answer["closed"] = json!(closed);
    answer["stage_actions"] = stage_actions;
    answer["message"] = json!(message);
    answer["next_step"] = json!(
        "The counteroffer is sent: the club's reply arrives in the inbox (game_advance, then game_inbox_list)."
    );
    Ok(answer)
}

/// `game_trade_offer` with action counter: edit the terms of another club's cash or loan offer
/// and send them back with "Negociar Proposta", or read them back and undo them.
fn counter(arguments: &Value) -> ToolResult {
    let request = counter_request(arguments)?;
    let expected_id = arguments["message_id"].as_str();
    if panel_open(TRADE_TOOL)? {
        leave_card(TRADE_TOOL)?;
    }
    if let Some(reply) = read_trade_reply(request.index, expected_id)? {
        return counter_trade_reply(request.index, expected_id, &reply, &request, arguments);
    }
    let (card, root, id) = resolve_trade_for_index(request.index, expected_id)?;
    if card == Card::Trade {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "a trade offer is not countered here",
            "Answer it with action accept, reject or advice; counter works on a cash or loan offer's card.",
        ));
    }
    let opened = read_card(card, &root)?;
    let actions_before = action_labels(&root)?;
    let before = offer_terms::snapshot()?;
    // The kind is the card's: its loan and transfer buttons are never pressed here.
    let loan = before["texts"]["loan"].is_array();
    let (sections, other): (&[offer_terms::Section], &[&str]) = if loan {
        (&offer_terms::Section::LOAN, &["fees", "fee"])
    } else {
        (
            &offer_terms::Section::TRANSFER,
            &["loan_terms", "loan_options"],
        )
    };
    if let Some(key) = other
        .iter()
        .find(|key| arguments.get(**key).is_some_and(|value| !value.is_null()))
    {
        return Err(ToolError::invalid(
            format!(
                "{key} does not apply: the offer is a {}",
                if loan { "loan" } else { "transfer" }
            ),
            "Leave it out; read the offer (action read) to see its terms.",
        ));
    }
    let requests = offer_terms::parse_requests(arguments, sections)?;
    if requests.is_empty() && request.fee.is_none() && !request.suggestion {
        return Err(ToolError::invalid(
            "a counteroffer changes at least one term",
            "Pass the terms to change, a fee, or use_suggestion.",
        ));
    }
    let types = match offer_terms::types(sections) {
        Ok(types) => types,
        Err(error) => return Err(undo_counter(&before, error)),
    };
    if let Err(error) = offer_terms::validate(&requests, &types) {
        return Err(undo_counter(&before, error));
    }
    let shaped = match shape_counter(&root, &request, &requests) {
        Ok(shaped) => shaped,
        Err(error) => return Err(undo_counter(&before, error)),
    };
    pause();
    let read = offer_terms::read_all(sections)
        .and_then(|read| Ok((read, card_texts(&root)?, action_labels(&root)?)));
    let (read, texts, actions) = match read {
        Ok(read) => read,
        Err(error) => return Err(undo_counter(&before, error)),
    };
    let offer = parse_incoming_transfer(&texts);
    // The club's reply to a counteroffer shows "Negociar Proposta" before any edit (live
    // 2026-12-04), so the action alone does not tell the terms changed: the terms must differ.
    let unchanged = match offer_terms::snapshot() {
        Ok(after) => after["texts"] == before["texts"],
        Err(error) => return Err(undo_counter(&before, error)),
    };
    if unchanged {
        let error = ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the edits leave the offer's terms as they were, so nothing can be sent",
            "Change a term to something else, or answer the offer with accept or reject.",
        );
        return Err(undo_counter(&before, error));
    }
    let bound_negotiate = crate::game::ui::speak_to_action_label(RESPONSE_NEGOTIATE)?;
    let has_negotiate = bound_negotiate.is_some()
        || actions
            .iter()
            .any(|action| action_starts_with(action, NEGOTIATE));
    if !has_negotiate {
        let error = ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the card shows no Negociar Proposta after the edits, so nothing can be sent",
            "The edits leave the offer's terms as they were: change a term to something else, or answer the offer with accept or reject.",
        )
        .with_details(json!({ "actions": actions }));
        return Err(undo_counter(&before, error));
    }
    let mut reply = json!({
        "kind": if loan { "loan" } else { "transfer" },
        "club": if offer["club"].is_null() { &opened["club"] } else { &offer["club"] },
        "player": offer["player"],
        "offered": opened["terms"],
        "advice": opened["advice"],
        "used_suggestion": shaped.used_suggestion,
        "fee": shaped.fee_set,
        "terms": offer["terms"],
        "terms_set": shaped.terms_set,
        "transfer_cost": offer["transfer_cost"],
        "total_cost": offer["total_cost"],
        "notes": offer["notes"],
        "actions": actions,
    });
    for section in sections {
        reply[section.key()] = read[section.key()].clone();
    }
    if !request.submit {
        let undone = offer_terms::restore(&before)?;
        let now = action_labels(&root)?;
        if now != actions_before {
            return Err(not_confirmed(
                "counter",
                "the offer's terms were undone but its actions are not the ones it opened with",
            )
            .with_details(json!({ "before": actions_before, "now": now })));
        }
        reply["submitted"] = json!(false);
        reply["undone"] = json!(undone);
        reply["actions_restored"] = json!(now);
        reply["next_step"] = json!(
            "Nothing was sent: the card's terms are undone to the offer's and the card is still open. Call again with apply: true to send the counteroffer."
        );
        return Ok(reply);
    }

    let texts = card_texts(&root)?;
    let bound_negotiate = crate::game::ui::speak_to_action_label(RESPONSE_NEGOTIATE)?;
    let button = action_texts(&texts)
        .into_iter()
        .find(|text| {
            plain(text).is_some_and(|label| {
                bound_negotiate
                    .as_deref()
                    .is_some_and(|want| label.eq_ignore_ascii_case(want))
                    || (bound_negotiate.is_none() && action_starts_with(&label, NEGOTIATE))
            })
        })
        .ok_or_else(|| not_confirmed("counter", "the Negociar Proposta action went away"))?;
    let pressed = plain(button);
    press(button)?;
    let mut dialog = None;
    let closed = wait_tries("counter", "the offer card closing", COUNTER_READS, || {
        if dialog.is_none() && panel_open(CONFIRM_DIALOG)? {
            dialog = Some(answer_dialog(true)?);
            return Ok(None);
        }
        Ok((!panel_open(OFFER_TOOL)?).then_some(()))
    });
    // The message is read either way, so a card that stayed open still tells whether the
    // counteroffer went out.
    let id = id.unwrap_or_default();
    let mut message = None;
    let responded = wait_tries(
        "counter",
        "the offer's message reading as answered",
        MESSAGE_READS,
        || {
            message = crate::game::career::message_by_id(&id)?;
            Ok(message
                .as_ref()
                .is_some_and(|message| message["responded"] == json!(true))
                .then_some(()))
        },
    );
    if let Err(error) = closed.and(responded) {
        return Err(not_confirmed(
            "counter",
            format!(
                "Negociar Proposta was pressed but {}",
                error.message.trim_start_matches("counter: ")
            ),
        )
        .with_details(json!({
            "pressed": pressed,
            "dialog": dialog,
            "card_open": panel_open(OFFER_TOOL).unwrap_or(true),
            "message": message,
        })));
    }
    reply["submitted"] = json!(true);
    reply["pressed"] = json!(pressed);
    reply["dialog"] = json!(dialog);
    reply["message"] = json!(message);
    reply["next_step"] = json!(
        "The counteroffer is sent: game_transfer_activity_read shows the offer as negotiated, and the club's reply arrives in the inbox (game_advance, then game_inbox_list). The reply is a new offer card, answered with this tool."
    );
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn trade_counter_items_parse_give_receive_values_amounts_and_removals() {
        let items = parse_trade_items(&json!({
            "give": [{"kind": "Player", "value": " Felipe Andrade "}],
            "receive": [
                {"kind": "General Allocation Money", "euros": 250_000},
                {"kind": "Player", "value": "Duncan McGuire", "remove": true},
                {"kind": "Draft Allocation", "euros": 0, "remove": true},
            ]
        }))
        .unwrap();
        assert_eq!(
            items,
            vec![
                TradeItemRequest {
                    side: TradeSide::Give,
                    kind: "Player".into(),
                    value: Some("Felipe Andrade".into()),
                    euros: None,
                    remove: false,
                },
                TradeItemRequest {
                    side: TradeSide::Receive,
                    kind: "General Allocation Money".into(),
                    value: None,
                    euros: Some(250_000),
                    remove: false,
                },
                TradeItemRequest {
                    side: TradeSide::Receive,
                    kind: "Player".into(),
                    value: Some("Duncan McGuire".into()),
                    euros: None,
                    remove: true,
                },
                TradeItemRequest {
                    side: TradeSide::Receive,
                    kind: "Draft Allocation".into(),
                    value: None,
                    euros: Some(0),
                    remove: true,
                },
            ]
        );
        assert_eq!(items[0].side.key(), "give");
        assert_eq!(items[1].side.frame(), TRADE_RECEIVED_FRAME);
    }

    #[test]
    fn trade_counter_items_refuse_bad_shapes_before_touching_the_game() {
        let refused = |arguments: Value| parse_trade_items(&arguments).is_err();
        assert!(refused(json!({})));
        assert!(refused(json!({"give": []})));
        assert!(refused(json!({"give": "Player"})));
        assert!(refused(json!({"give": ["Player"]})));
        assert!(refused(json!({"give": [{"value": "Felipe Andrade"}]})));
        assert!(refused(
            json!({"give": [{"kind": "  ", "value": "Felipe Andrade"}]})
        ));
        assert!(refused(json!({"give": [{"kind": "Player"}]})));
        assert!(refused(json!({"give": [{"kind": "Player", "value": " "}]})));
        assert!(refused(json!({"give": [{"kind": "Player", "value": 3}]})));
        assert!(refused(
            json!({"receive": [{"kind": "General Allocation Money", "euros": -1}]})
        ));
        assert!(refused(
            json!({"receive": [{"kind": "General Allocation Money", "euros": "1M"}]})
        ));
        assert!(refused(
            json!({"give": [{"kind": "Player", "value": "A", "euros": 1}]})
        ));
        assert!(refused(
            json!({"give": [{"kind": "Player", "value": "A", "remove": "yes"}]})
        ));
    }

    #[test]
    fn trade_counter_builder_removes_restores_and_sets_amount_via_mock_bridge() {
        use std::sync::{Arc, Mutex};

        use serde_json::Value;

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        #[derive(Clone)]
        struct Row {
            id: &'static str,
            side: TradeSide,
            kind: &'static str,
            value: Option<&'static str>,
            euros: Option<i64>,
        }

        struct State {
            rows: Vec<Row>,
            undo: Vec<Vec<Row>>,
            presses: Vec<String>,
        }

        fn el(
            path: &str,
            kind: &str,
            name: Option<&str>,
            text: Option<&str>,
            ancestors: &[&str],
            classes: &[&str],
        ) -> Value {
            json!({
                "path": path,
                "type": kind,
                "name": name,
                "text": text,
                "shown": true,
                "enabled": true,
                "children": 0,
                "ancestors": ancestors,
                "classes": classes,
            })
        }

        fn amount_text(euros: i64) -> String {
            if euros % 1000 == 0 {
                format!("€{}K", euros / 1000)
            } else {
                format!("€{euros}")
            }
        }

        fn row_elements(state: &State, side: TradeSide, out: &mut Vec<Value>) {
            for row in &state.rows {
                if row.side != side {
                    continue;
                }
                let path = format!("0/trade/row/{}", row.id);
                let ancestors: &[&str] = match side {
                    TradeSide::Give => &[TRADE_OFFERED_LIST, TRADE_OFFERED_FRAME],
                    TradeSide::Receive => &[TRADE_RECEIVED_LIST, TRADE_RECEIVED_FRAME],
                };
                out.push(el(
                    &path,
                    "VisualElement",
                    Some(TRADE_ROW),
                    None,
                    ancestors,
                    &[],
                ));
                out.push(el(
                    &format!("{path}/kind"),
                    "SIText",
                    Some(TRADE_ROW_TYPE),
                    Some(row.kind),
                    ancestors,
                    &[],
                ));
                if let Some(value) = row.value {
                    out.push(el(
                        &format!("{path}/dropdown"),
                        "SIDropdown",
                        Some(TRADE_ROW_DROPDOWN),
                        None,
                        ancestors,
                        &[],
                    ));
                    out.push(el(
                        &format!("{path}/dropdown/value"),
                        "SIText",
                        Some("text"),
                        Some(value),
                        ancestors,
                        &[],
                    ));
                }
                if let Some(euros) = row.euros {
                    out.push(el(
                        &format!("{path}/money"),
                        MONEY_FIELD,
                        None,
                        None,
                        ancestors,
                        &[],
                    ));
                    out.push(el(
                        &format!("{path}/money/preview"),
                        "SIText",
                        None,
                        Some(&amount_text(euros)),
                        ancestors,
                        &[TRADE_AMOUNT_PREVIEW],
                    ));
                }
                out.push(el(
                    &format!("{path}/remove"),
                    "SIButton",
                    Some(TRADE_REMOVE_BUTTON),
                    None,
                    ancestors,
                    &[],
                ));
            }
        }

        fn elements(state: &State) -> Vec<Value> {
            let mut out = vec![
                el("0/trade", "VisualElement", Some(TRADE_TOOL), None, &[], &[]),
                el(
                    "0/trade/received-header",
                    "SIText",
                    Some(RECEIVED),
                    Some("Items to be Received"),
                    &[],
                    &[],
                ),
                el(
                    "0/trade/received-club",
                    "SIText",
                    Some("text"),
                    Some("Seattle"),
                    &[],
                    &[],
                ),
            ];
            row_elements(state, TradeSide::Receive, &mut out);
            out.push(el(
                "0/trade/offered-header",
                "SIText",
                Some(OFFERED),
                Some("Items to be Offered"),
                &[],
                &[],
            ));
            out.push(el(
                "0/trade/offered-club",
                "SIText",
                Some("text"),
                Some("Houston"),
                &[],
                &[],
            ));
            row_elements(state, TradeSide::Give, &mut out);
            out.push(el(
                "0/trade/undo",
                "SIButton",
                Some(TRADE_UNDO_BUTTON),
                None,
                &[TRADE_UNDO_SWITCH],
                &[],
            ));
            out
        }

        let state = Arc::new(Mutex::new(State {
            rows: vec![
                Row {
                    id: "player",
                    side: TradeSide::Give,
                    kind: "Player",
                    value: Some("Felipe Andrade"),
                    euros: None,
                },
                Row {
                    id: "gam",
                    side: TradeSide::Receive,
                    kind: "General Allocation Money",
                    value: None,
                    euros: Some(250_000),
                },
            ],
            undo: Vec::new(),
            presses: Vec::new(),
        }));
        let shared = state.clone();
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let mut state = shared.lock().unwrap();
            let path = request["path"].as_str().unwrap_or_default().to_string();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => json!({ "open_panels": [TRADE_TOOL] }),
                "ui_find" => crate::game::ui::fake::find(&elements(&state), &request),
                "ui_press" => {
                    state.presses.push(path.clone());
                    if path == "0/trade/undo" {
                        if let Some(rows) = state.undo.pop() {
                            state.rows = rows;
                        }
                    } else if let Some(id) = path
                        .strip_prefix("0/trade/row/")
                        .and_then(|rest| rest.strip_suffix("/remove"))
                    {
                        let before = state.rows.clone();
                        state.rows.retain(|row| row.id != id);
                        state.undo.push(before);
                    }
                    json!({ "dispatched": true })
                }
                "ui_set_value" => {
                    let value = request["value"].as_i64().unwrap();
                    if let Some(id) = path
                        .strip_prefix("0/trade/row/")
                        .and_then(|rest| rest.strip_suffix("/money"))
                    {
                        if let Some(row) = state.rows.iter_mut().find(|row| row.id == id) {
                            row.euros = Some(value);
                        }
                    }
                    json!({ "value": value })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        let before = trade_items_snapshot("0/trade").unwrap();
        assert_eq!(before["give"]["items"][0]["kind"], json!("Player"));
        assert_eq!(before["give"]["items"][0]["value"], json!("Felipe Andrade"));
        assert_eq!(
            before["receive"]["items"][0]["kind"],
            json!("General Allocation Money")
        );
        assert_eq!(before["receive"]["items"][0]["value"], json!("€250K"));

        let removed = remove_trade_item(
            "0/trade",
            &TradeItemRequest {
                side: TradeSide::Give,
                kind: "Player".into(),
                value: Some("Felipe Andrade".into()),
                euros: None,
                remove: true,
            },
        )
        .unwrap();
        assert_eq!(
            removed,
            json!({ "kind": "Player", "value": "Felipe Andrade", "euros": null })
        );
        assert!(
            trade_rows("0/trade")
                .unwrap()
                .iter()
                .all(|row| row.side != TradeSide::Give)
        );

        let undone = trade_restore("0/trade", &before).unwrap();
        assert_eq!(undone, 1);
        assert_eq!(trade_items_snapshot("0/trade").unwrap(), before);
        assert_eq!(
            state.lock().unwrap().presses,
            vec!["0/trade/row/player/remove", "0/trade/undo"]
        );

        let row = trade_rows("0/trade")
            .unwrap()
            .into_iter()
            .find(|row| row.side == TradeSide::Receive)
            .unwrap();
        set_trade_row_amount("0/trade", &row, 300_000).unwrap();
        let after = trade_items_snapshot("0/trade").unwrap();
        assert_eq!(after["receive"]["items"][0]["value"], json!("€300K"));
        assert_eq!(after["give"], before["give"]);
    }

    #[test]
    fn trade_counter_labels_compare_case_insensitively_after_trimming() {
        assert!(trade_same_label(" Player ", "player"));
        assert!(!trade_same_label("Player", "Player Rights"));
    }
}
