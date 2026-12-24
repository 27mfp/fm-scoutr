//! A message as the inbox screen shows it, and the staff advice it carries (ADR 0011: composed in
//! Rust on `ui_find` and `ui_press`).
//!
//! `game_inbox_read` returns the game's own record of a message; its substance (a match analysis,
//! a scouting list, a coach's advice) is in the attachments the inbox screen draws below the body.
//! `game_inbox_view` reads those, in screen order, and parses a **staff advice** card when one is
//! there. `game_advice_apply` presses the actions of chosen advice items and confirms each by the
//! row's own "actioned" text.
//!
//! Live (2026-12-01, Houston career): the card is a `SuggestionProvider` header (`TopicLabelText`
//! "Conselho de Treino", `SuggestionProviderPersonText`, `SuggestionProviderPersonRoleText`) over an
//! `ActionsList`: a group heading ("Treino Individual para Começar (1)"), then per item the subject
//! (`primary-text` under `IsPlayer` or `IsNonPlayer`), the subject's description, the advice text
//! and the action (`SuggestionActionButtonLabel` under `SuggestionActionButtonServerProcess`).
//! Pressing the action applied it at once: the button gave way to `SuggestionActionedText`
//! ("Treino definido").
//!
//! A tactical advice card ("Conselho táctico", from the assistant manager) has a team as the
//! subject of its mentality and team-instruction items (`text` under `ClubButton`/`TeamVisible`)
//! and players for its opposition instructions; every action is "Aplicar no próximo jogo", a plain
//! `text` under `SuggestionActionButtonVisible`/`TacticsCategorySwitch`. It applies at once as
//! well: live (2026-12-01) pressing one gave way to "Instrução adicionada" with no screen opened.

use serde_json::{Map, Value, json};

use crate::game::bridge;
use crate::game::career::open_message;
use crate::game::ui::*;
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// The inbox screen's panel element; only what is under it belongs to the open message.
const INBOX: &str = "PortalMessagesTool";
/// The open message's own title, to know the screen shows the message asked for.
const MESSAGE_TITLE: &str = "MessageTitle";
const SENDER_NAME: &str = "SenderName";
/// Everything the inbox screen draws for the open message: its body and its attachments.
const ATTACHMENTS: &str = "MessageAttachments";
const BODY: &str = "MessageBodyText";
/// The staff advice card.
const TOPIC: &str = "TopicLabelText";
const PROVIDER: &str = "SuggestionProviderPersonText";
const PROVIDER_ROLE: &str = "SuggestionProviderPersonRoleText";
const ACTIONS_LIST: &str = "ActionsList";
const PLAYER_SUBJECT: &str = "IsPlayer";
const STAFF_SUBJECT: &str = "IsNonPlayer";
const SUBJECT_CELL: &str = "PersonVisible";
const CELL_TEXT: &str = "primary-text";
/// A team as the subject ("Houston" for a mentality or a team instruction): its club button.
const TEAM_SUBJECT: &str = "TeamVisible";
const TEAM_TEXT: &str = "text";
const ACTION_LABEL: &str = "SuggestionActionButtonLabel";
/// A tactical action ("Aplicar no próximo jogo") is a plain `text` under the action's frame.
const ACTION_FRAME: &str = "SuggestionActionButtonVisible";
/// The action that applies at once; another kind would open a screen.
const APPLIES_AT_ONCE: &str = "SuggestionActionButtonServerProcess";
/// A tactical action (a mentality, a team or an opposition instruction for the next match).
const TACTICAL_ACTION: &str = "TacticsCategorySwitch";
const ACTIONED: &str = "SuggestionActionedText";
/// Polls for an attachment to bind and settle.
const BIND_TRIES: u32 = 20;
/// Polls for one advice action to show as done.
const ACTIONED_TRIES: u32 = 20;

/// One advice item of a staff advice card.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Item {
    pub(crate) group: String,
    pub(crate) subject: String,
    pub(crate) detail: Option<String>,
    pub(crate) advice: Option<String>,
    /// The action's label and path while it is still to be taken.
    pub(crate) action: Option<(String, String)>,
    pub(crate) applies_at_once: bool,
    /// What the row says once the action is taken ("Treino definido").
    pub(crate) done: Option<String>,
}

impl Item {
    fn to_json(&self, index: usize) -> Value {
        json!({
            "index": index,
            "group": self.group,
            "subject": self.subject,
            "detail": self.detail,
            "advice": self.advice,
            "action": self.action.as_ref().map(|(label, _)| label),
            "applies_at_once": self.action.as_ref().map(|_| self.applies_at_once),
            "done": self.done,
        })
    }

    /// The same item in a later read: the subject and the advice name it.
    fn same(&self, other: &Item) -> bool {
        self.subject == other.subject && self.advice == other.advice
    }
}

fn plain(element: &Element) -> String {
    strip_markup(element.text.as_deref().unwrap_or_default())
}

fn named(element: &Element, name: &str) -> bool {
    element.name.as_deref() == Some(name)
}

/// The ancestors right above an element, nearest first, match `names`.
fn right_under(element: &Element, names: &[&str]) -> bool {
    element.ancestors.len() >= names.len()
        && element
            .ancestors
            .iter()
            .zip(names)
            .all(|(ancestor, name)| ancestor == name)
}

/// The advice items, from the texts under one `ActionsList` in screen order.
///
/// A group heading is a nameless text right under `View`/`ActionsList`; an item starts at its
/// subject and gathers the description, the advice and the action or its "actioned" text that
/// follow it.
pub(crate) fn parse_items(texts: &[Element]) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    let mut group = String::new();
    for text in texts.iter().filter(|text| text.shown) {
        let content = plain(text);
        if content.is_empty() {
            continue;
        }
        if text.name.is_none() && right_under(text, &["View", ACTIONS_LIST]) {
            group = content;
        } else if (named(text, CELL_TEXT)
            && (text.under(PLAYER_SUBJECT) || text.under(STAFF_SUBJECT)))
            || (named(text, TEAM_TEXT) && text.under(TEAM_SUBJECT))
        {
            items.push(Item {
                group: group.clone(),
                subject: content,
                ..Item::default()
            });
        } else if let Some(item) = items.last_mut() {
            if named(text, CELL_TEXT) && text.under(SUBJECT_CELL) && item.detail.is_none() {
                item.detail = Some(content);
            } else if text.name.is_none() && right_under(text, &["View", "View", ACTIONS_LIST]) {
                item.advice = Some(content);
            } else if named(text, ACTION_LABEL)
                || (named(text, TEAM_TEXT) && text.under(ACTION_FRAME))
            {
                item.action = Some((content, text.path.clone()));
                item.applies_at_once = text.under(APPLIES_AT_ONCE) || text.under(TACTICAL_ACTION);
            } else if named(text, ACTIONED) {
                item.done = Some(content);
            }
        }
    }
    items
}

/// The SIText under `path`, in screen order, and whether the search saw the whole subtree.
fn texts_under(path: &str) -> Result<(Vec<Element>, bool), ToolError> {
    let reply = bridge::ui_find(Map::from_iter([
        ("type".to_string(), json!("SIText")),
        ("under".to_string(), json!(path)),
        ("limit".to_string(), json!(FIND_LIMIT)),
    ]))?;
    let texts = reply["matches"]
        .as_array()
        .map(|matches| matches.iter().map(Element::parse).collect())
        .unwrap_or_default();
    Ok((texts, reply["complete"].as_bool().unwrap_or(false)))
}

fn first_under(name: &str, path: &str) -> Result<Option<Element>, ToolError> {
    Ok(shown(json!({ "name": name, "under": path }))?
        .into_iter()
        .next())
}

fn inbox_panel() -> Result<Element, ToolError> {
    find(json!({ "name": INBOX, "type": "Panel" }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed("message", "the inbox screen is not open"))
}

/// The open message's texts once they stop changing: the title shown is the message's, and two
/// reads in a row agree.
pub(crate) fn settled_texts(title: &str) -> Result<(Element, Vec<Element>, bool), ToolError> {
    let panel = inbox_panel()?;
    wait_tries("message", "the message showing", BIND_TRIES, || {
        Ok(first_under(MESSAGE_TITLE, &panel.path)?
            .filter(|shown| plain(shown).trim() == strip_markup(title).trim())
            .map(|_| ()))
    })?;
    let attachments = wait_tries("message", "the message's attachments", BIND_TRIES, || {
        first_under(ATTACHMENTS, &panel.path)
    })?;
    let mut last: Option<Vec<String>> = None;
    let mut read = (Vec::new(), false);
    for _ in 0..BIND_TRIES {
        read = texts_under(&attachments.path)?;
        let now: Vec<String> = read.0.iter().filter(|t| t.shown).map(plain).collect();
        if last.as_ref() == Some(&now) && now.len() > 1 {
            break;
        }
        last = Some(now);
        pause();
    }
    Ok((attachments, read.0, read.1))
}

/// The advice cards under the attachments: one per `ActionsList`, with the card's topic and
/// provider in screen order.
fn read_advice(attachments: &Element) -> Result<Vec<Value>, ToolError> {
    let lists = shown(json!({ "name": ACTIONS_LIST, "under": attachments.path }))?;
    let topics = shown(json!({ "name": TOPIC, "under": attachments.path }))?;
    let providers = shown(json!({ "name": PROVIDER, "under": attachments.path }))?;
    let roles = shown(json!({ "name": PROVIDER_ROLE, "under": attachments.path }))?;
    let mut cards = Vec::new();
    let mut next_index = 0;
    for (n, list) in lists.iter().enumerate() {
        let (texts, complete) = texts_under(&list.path)?;
        let items = parse_items(&texts);
        let text_of = |found: &[Element]| found.get(n).map(plain);
        cards.push(json!({
            "topic": text_of(&topics),
            "provider": text_of(&providers),
            "role": text_of(&roles),
            "items": items
                .iter()
                .enumerate()
                .map(|(i, item)| item.to_json(next_index + i))
                .collect::<Vec<_>>(),
            "complete": complete,
        }));
        next_index += items.len();
    }
    Ok(cards)
}

/// All advice items of the open message, across cards, numbered as `game_inbox_view` lists them.
fn all_items(attachments: &Element) -> Result<Vec<Item>, ToolError> {
    let mut items = Vec::new();
    for list in shown(json!({ "name": ACTIONS_LIST, "under": attachments.path }))? {
        items.extend(parse_items(&texts_under(&list.path)?.0));
    }
    Ok(items)
}

/// The texts a reader wants: shown, not empty, without the attachments' table headings.
fn readable(texts: &[Element]) -> Vec<Value> {
    texts
        .iter()
        .filter(|text| text.shown && !text.under("column-headers"))
        .filter_map(|text| {
            let content = plain(text);
            (!content.is_empty()).then(|| json!({ "name": text.name, "text": content }))
        })
        .collect()
}

fn index_arg(arguments: &Value) -> Option<i64> {
    arguments.get("index").and_then(Value::as_i64)
}

/// The `game_inbox_view` tool: open a message and read it as the inbox screen shows it.
pub fn inbox_view(arguments: &Value) -> ToolResult {
    let (message, actions) = open_message(index_arg(arguments))?;
    let (attachments, texts, complete) = settled_texts(&message.title)?;
    let panel = inbox_panel()?;
    let sender = first_under(SENDER_NAME, &panel.path)?.map(|found| plain(&found));
    let body = texts.iter().find(|text| named(text, BODY)).map(plain);
    let advice = read_advice(&attachments)?;
    let pending = advice
        .iter()
        .flat_map(|card| card["items"].as_array().cloned().unwrap_or_default())
        .filter(|item| item["action"].is_string())
        .count();
    Ok(json!({
        "message": { "index": message.index, "title": message.title },
        "sender": sender,
        "body": body,
        "actions": actions.iter().filter_map(|a| a.text.clone()).collect::<Vec<_>>(),
        "texts": readable(&texts),
        "complete": complete,
        "advice": advice,
        "next_step": if pending > 0 {
            format!("{pending} advice item(s) can be acted on: call game_advice_apply with this index and the items to take.")
        } else {
            "Read only: nothing was pressed.".to_string()
        },
    }))
}

/// The items `game_advice_apply` was asked for: numbers, or every pending one.
fn chosen(arguments: &Value, items: &[Item]) -> Result<Vec<usize>, ToolError> {
    let pending: Vec<usize> = (0..items.len())
        .filter(|&i| items[i].action.is_some())
        .collect();
    let Some(asked) = arguments.get("items") else {
        return Err(ToolError::new(
            Code::InvalidArgument,
            Backend::None,
            "game_advice_apply: items is required: a list of item numbers, or \"all\"",
            "Call game_inbox_view to list the advice, then pass items.",
        ));
    };
    if asked.as_str() == Some("all") {
        return Ok(pending);
    }
    let numbers: Option<Vec<usize>> = asked.as_array().map(|list| {
        list.iter()
            .filter_map(|n| n.as_u64().map(|n| n as usize))
            .collect()
    });
    let Some(numbers) = numbers.filter(|n| !n.is_empty()) else {
        return Err(ToolError::new(
            Code::InvalidArgument,
            Backend::None,
            "game_advice_apply: items takes a list of item numbers or \"all\"",
            "Pass items as [0, 2] or \"all\".",
        ));
    };
    if let Some(&bad) = numbers.iter().find(|&&n| n >= items.len()) {
        return Err(ToolError::new(
            Code::InvalidArgument,
            Backend::None,
            format!(
                "game_advice_apply: the message has {} advice item(s); there is no item {bad}",
                items.len()
            ),
            "Call game_inbox_view for the item numbers.",
        ));
    }
    Ok(numbers)
}

/// The `game_advice_apply` tool: take the actions of chosen advice items of one message.
/// Press one advice action and wait for what it did: `Ok(done)` once the row shows as actioned,
/// `Err(panel)` when a screen opened over the message instead.
///
/// An action that approaches someone ("Abordar Para Assinar") opens its screen (a contract
/// negotiation) over the message instead of marking the row. Live (2026-12-09, Francesc Cos) the
/// inbox tore the card down before `ContractNegotiationTool` showed in `open_panels`, so a read of
/// the rows raised "no longer resolves": that read counts as "not yet", and the next poll finds
/// the screen that opened (#191).
fn press_action(
    attachments: &Element,
    wanted: &Item,
    path: &str,
    subject: &str,
) -> Result<Result<Option<String>, String>, ToolError> {
    let before = open_panels()?;
    bridge::ui_press(path, None, false)?;
    wait_tries(
        "advice",
        &format!("the advice for {subject} showing as actioned"),
        ACTIONED_TRIES,
        || {
            if let Some(panel) = open_panels()?
                .into_iter()
                .find(|panel| !before.contains(panel))
            {
                return Ok(Some(Err(panel)));
            }
            match all_items(attachments) {
                Ok(items) => Ok(items
                    .into_iter()
                    .find(|item| item.same(wanted) && item.action.is_none())
                    .map(|item| Ok(item.done))),
                Err(error) if is_stale_path(&error) => Ok(None),
                Err(error) => Err(error),
            }
        },
    )
}

pub fn advice_apply(arguments: &Value) -> ToolResult {
    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let (message, _) = open_message(index_arg(arguments))?;
    let (attachments, _, _) = settled_texts(&message.title)?;
    let items = all_items(&attachments)?;
    if items.is_empty() {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("message {:?} carries no staff advice", message.title),
            "Call game_inbox_view to see what the message holds.",
        ));
    }
    let selected = chosen(arguments, &items)?;
    let planned_items: Vec<Value> = selected
        .iter()
        .map(|&n| {
            let item = &items[n];
            let will_apply = item.action.is_some() && item.applies_at_once;
            json!({
                "index": n,
                "subject": item.subject,
                "action": item.action.as_ref().map(|(label, _)| label),
                "applies_at_once": item.applies_at_once,
                "will_apply": will_apply,
                "done": item.done,
            })
        })
        .collect();
    let planned_count = planned_items
        .iter()
        .filter(|entry| entry["will_apply"] == json!(true))
        .count();

    if !apply {
        return Ok(json!({
            "applied": false,
            "dry_run": true,
            "message": { "index": message.index, "title": message.title },
            "planned_count": planned_count,
            "results": planned_items,
            "next_step": format!(
                "Dry run: nothing was pressed. Call game_advice_apply with apply: true and expect: {planned_count} to apply these advice items."
            ),
        }));
    }

    crate::write_guard::check_expect(arguments, planned_count, "advice items")?;

    let mut results = Vec::new();
    let mut opened: Option<String> = None;
    for n in selected {
        let wanted = &items[n];
        let now = all_items(&attachments)?;
        let Some(current) = now.iter().find(|item| item.same(wanted)) else {
            results.push(json!({ "index": n, "subject": wanted.subject, "result": "not_found" }));
            continue;
        };
        let Some((label, path)) = current.action.clone() else {
            results.push(json!({
                "index": n, "subject": current.subject, "result": "already_done", "done": current.done,
            }));
            continue;
        };
        if !current.applies_at_once {
            results.push(json!({
                "index": n, "subject": current.subject, "action": label, "result": "skipped",
                "reason": "the action opens a screen rather than applying at once",
            }));
            continue;
        }
        let outcome = press_action(&attachments, wanted, &path, &current.subject)?;
        match outcome {
            Ok(done) => results.push(json!({
                "index": n, "subject": current.subject, "action": label, "result": "applied", "done": done,
            })),
            Err(panel) => {
                results.push(json!({
                    "index": n, "subject": current.subject, "action": label, "result": "opened",
                    "panel": panel,
                }));
                opened = Some(panel);
                break;
            }
        }
    }
    if let Some(panel) = opened {
        let next_step = if panel == "ContractNegotiationTool" {
            "Call game_contract_negotiate to read the terms, then sign or cancel."
        } else {
            "Call game_state and game_ui_find to work the screen that opened."
        };
        return Ok(json!({
            "message": { "index": message.index, "title": message.title },
            "results": results,
            "opened": panel,
            "next_step": next_step,
        }));
    }
    let left = all_items(&attachments)?
        .iter()
        .filter(|item| item.action.is_some())
        .count();
    Ok(json!({
        "message": { "index": message.index, "title": message.title },
        "results": results,
        "pending": left,
        "next_step": "Call game_inbox_view to read the card again, or game_advance to play on.",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(name: Option<&str>, content: &str, ancestors: &[&str]) -> Element {
        Element::parse(&json!({
            "path": format!("0/{}", content.len()), "name": name, "text": content, "shown": true,
            "ancestors": ancestors,
        }))
    }

    #[test]
    fn a_training_card_reads_as_groups_of_items_with_their_actions() {
        let heading = ["View", ACTIONS_LIST, "ActionsListVariables"];
        let texts = vec![
            text(None, "Treino Individual para Começar (1)", &heading),
            text(
                Some("text"),
                "Assunto",
                &["frame 1000002670", "column-headers"],
            ),
            text(
                Some(CELL_TEXT),
                "<link=\"0\">Héctor Herrera</link>",
                &[PLAYER_SUBJECT, "frame", SUBJECT_CELL],
            ),
            text(
                Some(CELL_TEXT),
                "médio veterano de 35 anos",
                &["frame", SUBJECT_CELL],
            ),
            text(
                None,
                "Recomendo reforço muscular.",
                &["View", "View", ACTIONS_LIST],
            ),
            text(
                Some(ACTIONED),
                "Treino definido",
                &["SuggestionActionedFrame"],
            ),
            text(None, "Tarefas de treino a adicionar (1)", &heading),
            text(
                Some(CELL_TEXT),
                "Marcelo Santos",
                &[STAFF_SUBJECT, "frame", SUBJECT_CELL],
            ),
            text(
                None,
                "Sugiro que Marcelo Santos treine a posse.",
                &["View", "View", ACTIONS_LIST],
            ),
            text(
                Some(ACTION_LABEL),
                "Adicionar Tarefa de Preparadores",
                &[APPLIES_AT_ONCE, "ServerProcessOrCardActionSwitch"],
            ),
            text(Some("desc"), "Saltar para o topo", &heading),
        ];
        let items = parse_items(&texts);
        assert_eq!(items.len(), 2, "{items:?}");
        assert_eq!(items[0].group, "Treino Individual para Começar (1)");
        assert_eq!(items[0].subject, "Héctor Herrera");
        assert_eq!(
            items[0].detail.as_deref(),
            Some("médio veterano de 35 anos")
        );
        assert_eq!(items[0].done.as_deref(), Some("Treino definido"));
        assert!(items[0].action.is_none());
        assert_eq!(items[1].group, "Tarefas de treino a adicionar (1)");
        assert_eq!(items[1].detail, None, "a staff subject has no description");
        assert_eq!(
            items[1].action.as_ref().map(|(label, _)| label.as_str()),
            Some("Adicionar Tarefa de Preparadores")
        );
        assert!(items[1].applies_at_once);
        let json = items[1].to_json(1);
        assert_eq!(json["applies_at_once"], json!(true));
        assert_eq!(items[0].to_json(0)["applies_at_once"], Value::Null);
    }

    #[test]
    fn a_tactical_card_has_the_team_as_subject_and_actions_for_the_next_match() {
        let heading = ["View", ACTIONS_LIST, "ActionsListVariables"];
        let action = ["button", TACTICAL_ACTION, ACTION_FRAME, "View"];
        let texts = vec![
            text(None, "Mentalidade (1)", &heading),
            text(
                Some(TEAM_TEXT),
                "<link=\"0\">Houston</link>",
                &["ClubButton", "HasTeam", TEAM_SUBJECT],
            ),
            text(
                None,
                "Recomendo uma mentalidade equilibrada.",
                &["View", "View", ACTIONS_LIST],
            ),
            text(Some(TEAM_TEXT), "Aplicar no próximo jogo", &action),
            text(None, "Instruções sobre Oponentes (1)", &heading),
            text(
                Some(CELL_TEXT),
                "Carlo Holse",
                &[PLAYER_SUBJECT, "frame", SUBJECT_CELL],
            ),
            text(
                None,
                "Pressão constante a Carlo Holse.",
                &["View", "View", ACTIONS_LIST],
            ),
            text(Some(TEAM_TEXT), "Aplicar no próximo jogo", &action),
        ];
        let items = parse_items(&texts);
        assert_eq!(items.len(), 2, "{items:?}");
        assert_eq!(items[0].subject, "Houston");
        assert_eq!(items[0].group, "Mentalidade (1)");
        for item in &items {
            let (label, _) = item.action.as_ref().expect("an action");
            assert_eq!(label, "Aplicar no próximo jogo");
            assert!(item.applies_at_once, "a tactical action applies at once");
        }
    }

    #[test]
    fn the_items_argument_takes_numbers_or_all_and_refuses_the_rest() {
        let pending = Item {
            subject: "A".into(),
            action: Some(("Começar Treino".into(), "0/1".into())),
            ..Item::default()
        };
        let done = Item {
            subject: "B".into(),
            done: Some("Treino definido".into()),
            ..Item::default()
        };
        let items = vec![done, pending];
        assert_eq!(chosen(&json!({"items": "all"}), &items).unwrap(), vec![1]);
        assert_eq!(
            chosen(&json!({"items": [0, 1]}), &items).unwrap(),
            vec![0, 1]
        );
        assert_eq!(
            chosen(&json!({"items": [2]}), &items).unwrap_err().code,
            Code::InvalidArgument
        );
        assert!(chosen(&json!({}), &items).is_err());
        assert!(chosen(&json!({"items": []}), &items).is_err());
        assert!(chosen(&json!({"items": "some"}), &items).is_err());
    }

    #[test]
    fn an_action_that_opens_a_screen_over_a_torn_down_card_reports_the_screen() {
        use std::sync::{Arc, Mutex};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        // Live (2026-12-09): "Abordar Para Assinar" for Francesc Cos tore the advice card down
        // before `ContractNegotiationTool` showed in `open_panels`.
        let presses = Arc::new(Mutex::new(0usize));
        let reads_after = Arc::new(Mutex::new(0usize));
        let (p, r) = (presses.clone(), reads_after.clone());
        let base = ["PortalScreen", "OverviewTitleBar"];
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let pressed = *p.lock().unwrap() > 0;
            let reply = |result: Value| json!({"id": id_of(line), "ok": true, "result": result});
            match request["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = base.to_vec();
                    if pressed {
                        let mut reads = r.lock().unwrap();
                        *reads += 1;
                        // The first poll after the press still sees the old panels.
                        if *reads > 1 {
                            panels.push("ContractNegotiationTool");
                        }
                    }
                    reply(json!({"open_panels": panels})).to_string()
                }
                "ui_press" => {
                    *p.lock().unwrap() += 1;
                    reply(json!({"pressed": true})).to_string()
                }
                "ui_find" if pressed => json!({
                    "id": id_of(line),
                    "ok": false,
                    "error": "ArgumentException: path 0/6/0/attachments no longer resolves at step 43; call ui_find again"
                })
                .to_string(),
                "ui_find" => reply(json!({"matches": [], "complete": true})).to_string(),
                op => panic!("unexpected op {op}"),
            }
        });
        let _env = BridgeEnv::set(server.addr());
        let attachments = Element::parse(&json!({
            "path": "0/6/0/attachments", "name": ATTACHMENTS, "shown": true,
        }));
        let wanted = Item {
            subject: "Francesc Cos".into(),
            action: Some((
                "Abordar Para Assinar".into(),
                "0/6/0/attachments/7/action".into(),
            )),
            applies_at_once: true,
            ..Item::default()
        };
        let outcome = press_action(
            &attachments,
            &wanted,
            "0/6/0/attachments/7/action",
            &wanted.subject,
        )
        .expect("a torn-down card is not an error once a screen opened");
        assert_eq!(outcome, Err("ContractNegotiationTool".to_string()));
        assert_eq!(*presses.lock().unwrap(), 1);
    }
}
