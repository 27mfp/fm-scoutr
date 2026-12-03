//! An incoming offer for one of the club's own players (`TradeOfferTool`), opened from its inbox
//! message ("Ver Prop."): who offers what for what, the Director of Football's advice, and the
//! answer, accept or reject.
//!
//! Mapped live on 2026-12-01 on an MLS trade from Inter Miami: the card's bubbles and actions are
//! the interaction hub's (as on the transfer offer and contract cards); the items sit in two
//! sections, `items-to-be-received-text` then `items-offered-text`, each the club's name and then
//! rows of a kind (`primary-text`) and its value.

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
/// The message action that opens the offer ("Ver Prop.").
const VIEW_ACTION: &str = "Ver Prop";
/// The card's answers, by the start of their label.
const ANSWERS: [(&str, &str); 3] = [
    ("accept", "Aceitar"),
    ("reject", "Rejeitar"),
    ("advice", "Pedir opinião"),
];
/// Reads after an answer while the card closes or a confirmation opens.
const ANSWER_READS: u32 = 15;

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
        "title": texts.iter().filter(|text| named(text, TRADE_TITLE)).find_map(plain),
        "speaker": card["speaker"],
        "role": card["role"],
        "advice": card["says"],
        "actions": card["actions"],
        "receive": receive.into_value(),
        "give": give.into_value(),
    })
}

/// The open offer card's root.
fn trade_root() -> Result<Option<String>, ToolError> {
    if !panel_open(TRADE_TOOL)? {
        return Ok(None);
    }
    Ok(find(json!({ "name": TRADE_TOOL, "type": "Panel" }))?
        .into_iter()
        .next()
        .map(|panel| panel.path))
}

/// Open the offer of the inbox message at `index` through its "Ver Prop." action.
fn open_trade(index: i64) -> Result<String, ToolError> {
    let (message, actions) = open_message(Some(index))?;
    let labels: Vec<String> = actions.iter().filter_map(plain).collect();
    let view_labels = crate::game::labels::localized(&[VIEW_ACTION]);
    let view = actions
        .iter()
        .find(|action| {
            plain(action).is_some_and(|label| {
                let label = crate::game::labels::norm(&label);
                view_labels.iter().any(|view| label.starts_with(view.as_str()))
            })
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
    wait_for_panel("trade", TRADE_TOOL)?;
    wait_for("trade", "the offer binding", trade_root)
}

/// The `game_trade_offer` tool: read the incoming offer that is open, or the one an inbox message
/// holds, and optionally answer it.
pub fn trade_offer(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("read");
    let answer = match action {
        "read" => None,
        _ => Some(
            ANSWERS
                .iter()
                .find(|(key, _)| *key == action)
                .map(|(_, label)| *label)
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!("action {action:?} is not read, accept, reject or advice"),
                        "Pass action read, accept, reject or advice.",
                    )
                })?,
        ),
    };
    let root = match (
        trade_root()?,
        arguments.get("index").and_then(Value::as_i64),
    ) {
        (_, Some(index)) => open_trade(index)?,
        (Some(root), None) => root,
        (None, None) => {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "no offer is open",
                "Pass index, the inbox message offering a trade or a transfer for one of your players (game_inbox_list).",
            ));
        }
    };
    let before = parse_trade_offer(&card_texts(&root)?);
    let Some(label) = answer else {
        let mut reply = before;
        reply["next_step"] = json!(
            "Call again with action accept or reject to answer, or advice to ask the Director of Football first."
        );
        return Ok(reply);
    };

    let texts = card_texts(&root)?;
    let button = action_texts(&texts)
        .into_iter()
        .find(|text| plain(text).is_some_and(|shown| shown.starts_with(label)))
        .ok_or_else(|| {
            let mut error = ToolError::invalid(
                format!("the offer shows no {label:?} action"),
                "Read the offer and pick one of its actions.",
            );
            error.details = Some(Box::new(json!({ "actions": before["actions"] })));
            error
        })?;
    let pressed = plain(button);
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
        if !panel_open(TRADE_TOOL)? {
            return Ok(Some(true));
        }
        let now = parse_trade_offer(&card_texts(&root)?);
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
    if closed {
        reply["next_step"] = json!(
            "The offer is answered: the other club's reply arrives in the inbox (game_advance, then game_inbox_list)."
        );
    } else if last {
        let now = parse_trade_offer(&card_texts(&root)?);
        reply["advice"] = now["advice"].clone();
        reply["actions"] = now["actions"].clone();
        reply["next_step"] = json!(
            "The answer was sent but the card is still open: check the message with game_inbox_list (responded) before answering again."
        );
    } else {
        let now = parse_trade_offer(&card_texts(&root)?);
        reply["advice"] = now["advice"].clone();
        reply["actions"] = now["actions"].clone();
        reply["next_step"] = json!(
            "The card answered and is still open: read its advice, then call again with action accept or reject."
        );
    }
    Ok(reply)
}
