//! Playing a career forward and the screens that block it, composed in Rust over the UI bridge
//! primitives and the inbox ops (ADR 0011).
//!
//! `game_advance` presses Continue until something needs a decision and hands that decision to a
//! named tool: `game_inbox_open_action` opens a message's action, `game_meeting` holds the team
//! meeting it opens, `game_tactic_create` and `game_set_pieces_setup` drive the two induction
//! wizards. None of them sends a pointer event; every step is confirmed by a read.
//!
//! The anchors are element names, screen (panel) names, game events (`secondary_tabs`) and
//! `inbox_options` action ids, so the flows do not depend on the game's language. The few places
//! that still fall back to or consult display text (the meeting's end option, the message
//! keywords behind a next-step hint, and label-id fallbacks for older bridges) are named in the
//! doc comment of the constant or function that holds them. The choices a caller makes are the
//! labels the game shows.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::game::bridge;
use crate::game::labels::localized;
use crate::game::secondary_tabs;
use crate::game::tactics::{
    SET_PIECE_WIZARD, SetPiecesScreen, open_set_pieces_tool, wait_set_pieces_screen,
};
use crate::game::ui::*;
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// Screens, as `game_state` lists them in `open_panels`.
const INBOX: &str = "PortalMessagesTool";
const POST_MATCH_NEWS: &str = "PostMatchNewsPanel";
const MEETING: &str = "TeamSpeakToDynamicCard";
const PLAYER_MEETING: &str = "PlayerAndAgentMeetingDynamicCard";
const BOARD_MEETING: &str = "BoardMeetingDynamicCard";
/// A one-on-one quick chat (an agent asked about a player's availability, an interaction from the
/// player report): the same answer buttons as a meeting, ended by "Terminar conversa" under
/// [`QUICK_CHAT_EXIT`] (live 2026-12-09, Nico Williams' agent).
const QUICK_CHAT: &str = "QuickChatDynamicCard";
const MEETING_PANELS: [&str; 4] = [MEETING, PLAYER_MEETING, BOARD_MEETING, QUICK_CHAT];
const TACTIC_TOOL: &str = "TacticalPlannerTool";
const SET_PIECES_TOOL: &str = "OnThePitchSetPiecesTool";
const REGISTRATION_CARD: &str = "SquadRegistrationCard";
const NUMBERS_TOOL: &str = "SquadNumbersTool";

/// Element names that anchor the controls.
const CONTINUE_BUTTON: &str = "continue-button";
/// The portal screen, the menu bar's first tab, and what leads to the inbox from it.
const PORTAL: &str = "PortalScreen";
const MENU_BAR: &str = "MenuBar";
const PORTAL_BUTTON: &str = "PortalButton";
/// A full-screen view's title bar button back to the previous screen.
const BACK_BUTTON: &str = "BackButton";
const PORTAL_MESSAGES_TILE: &str = "Messages";
const HEADING: &str = "Heading";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const MARK_ALL_READ: &str = "MarkAllReadEnabled";
const NEWS_ITEM_BUTTON: &str = "NewsItemButton";
const HEADLINE: &str = "MessageHeadline";
const ACTION_BARS: [&str; 2] = [
    "MessagesActionButtonRemapper",
    "PortalMessagesToolActionBar",
];
const ACTION_TITLE: &str = "Title";
const MEETING_OPTIONS: &str = "NewsResponseOptionalButtons";
const MEETING_SUB_ACTIONS: &str = "SubActions";
const MEETING_ANSWER_BUTTON: &str = "SpeakToMeetingAnswerActionButton";
const OPTION_BUTTON: &str = "StandardButton";
const OPTION_TEXT: &str = "text";
const GROUP_TITLE: &str = "GroupTitle";
const MEETING_EXIT: &str = "continue-text";
/// The container holding a quick chat's "Terminar conversa" button once its options are spent.
const QUICK_CHAT_EXIT: &str = "ExitButtonsVisible";
const TACTIC_WIZARD: &str = "TacticalPlannerCreateNewTactic";
const TACTICS_INTRO: &str = "TacticsIntroductionDynamicCard";
const CLUB_TACTICS_BUTTON: &str = "ClubTacticsButton";
const CLOSE_BUTTON: &str = "close-button";
/// The tactic picker on a tactics screen that shows a tactic, its add control and the floating
/// menu that control opens.
const TACTIC_PICKER: &str = "tactics-picker";
const ADD_TACTIC: &str = "Add";
/// The "Sugerido" badge on a suggested formation: an SIText also named `title`, inside the row
/// beside the formation's own `title` (live 2026-12-01).
const SUGGESTED_BADGE: &str = "suggested-visible";
const DROPDOWN_ROW: &str = "DropdownRow";
const FLOATING_MENU: &str = "FloatingElement";
const STYLE_OPTIONS: &str = "tac-styles-options";
const STYLE_NEXT: &str = "ip-vis";
const IN_POSSESSION_OPTIONS: &str = "ip-formation";
const IN_POSSESSION_NEXT: &str = "oop-vis";
const OUT_OF_POSSESSION_OPTIONS: &str = "oop-formation";
const TACTIC_CONFIRM: &str = "confirm-vis";
const RADIO_TITLE: &str = "title";
/// The game's "are you sure" dialog, which some message actions open ("Usar equipa sugerida").
const CONFIRM_DIALOG: &str = "GenericModalDialog";
const DIALOG_TITLE: &str = "dialog-title";
const DIALOG_QUESTION: &str = "dialog-description";
const DIALOG_YES: &str = "si-visible-primary";
const DIALOG_NO: &str = "si-visible-secondary";

/// Continue presses a `game_advance` call makes unless told otherwise.
const DEFAULT_PRESSES: u64 = 10;
/// The most presses one call may ask for.
const MAX_PRESSES: u64 = 50;
/// A safety stop on the advance loop, far above any real run (every press is one pass or a few).
const MAX_PASSES: u32 = 1_000;
/// Polls the game gets to leave the messages state after they are marked read.
const MARK_READ_TRIES: u32 = 12;
/// Polls a posted answer gets to show in the inbox.
const ANSWER_TRIES: u32 = 10;
/// Rounds a meeting may run on the first option before it is ended.
/// Live (2026-12-01) the expectations meeting ran past 12 rounds on first options: it walks
/// every topic (league, cup, promises, code of conduct) before the game offers its end.
const MAX_ROUNDS: usize = 40;
/// Polls the next set of meeting options gets to appear.
const OPTION_TRIES: u32 = 12;
/// Polls a screen opened by the tab event gets before the flow falls back to the title-bar button.
const OPEN_TRIES: u32 = 10;
/// Pages scrolled at most to bring a message's headline into the inbox's virtualised list.
const HEADLINE_SCROLLS: u32 = 30;
/// The most steps the set-piece wizard may be walked through (it has six).
const SET_PIECE_PASSES: u32 = 12;
/// How far one scroll step moves a virtualised list: less than the rows it keeps bound, so
/// consecutive steps overlap and no row is skipped.
const SCROLL_STEP: f64 = 600.0;

/// The flow states in which the game waits on the inbox, as `game_state` names them.
const MESSAGE_STATES: [&str; 4] = [
    "Messages",
    "NextUnreadMessage",
    "NeedAction",
    PRESS_CONFERENCE,
];
/// The flow state of a press conference due (live 2026-12-01, after a match): its message answers
/// silently ("Enviar Adjunto"), but the title-bar button reads "Ir à Conferência de Imprensa" and
/// would open the conference, not the inbox.
const PRESS_CONFERENCE: &str = "PressConference";
/// The flow state after a match round where the title bar's `continue-button` clears the results
/// screen back into the normal continue loop (live 2026-12-04, #72).
const RESULTS_STATE: &str = "Results";
/// The flow states that belong to a match day: the lineup, the tactics and the match itself.
const MATCH_STATES: [&str; 4] = ["Fixtures", "Tactics", "SubmitTeam", "Match"];

/// Set-piece wizard buttons: located first by element name (ADR 0012 item 2), with label
/// fallbacks below. In English the start button uses a right single quotation mark ("Let’s go",
/// label id 20906); [`norm`] folds U+2019 to ASCII so both forms match.
const SET_PIECE_START_BUTTON: &str = "button-primary-trailing-icon-label";
const SET_PIECE_NEXT_BUTTON: &str = "buttons-next-primary-default";
const SET_PIECE_START: [&str; 2] = ["vamos lá", "let’s go"];
const SET_PIECE_NEXT: [&str; 1] = ["seguinte"];
const SET_PIECE_CONFIRM: [&str; 2] = ["confirmar", "confirm"];
/// Where the staff-suggestion badge sits in an option, in any language (live 2026-12-04: both
/// Portuguese "Sug. da Eq. Técnica" and English "Staff Preference" sit under `StaffPreference`
/// and `SIVisibleStaffPreference`).
const STAFF_PREFERENCE: &str = "StaffPreference";
/// The meeting's closing option ("Terminar conversa", "End Meeting", "End Chat", etc.), by label.
/// `"end meeting"` also resolves through the game's string table (ADR 0013).
const MEETING_END: [&str; 7] = [
    "terminar conversa",
    "terminar reunião",
    "concluir reunião",
    "end conversation",
    "end meeting",
    "end chat",
    "finish meeting",
];
/// Leaving a meeting: an early bail-out when dialogue choices remain, or natural dismissal when it
/// is the sole remaining option after at least one round.
const MEETING_LEAVE: [&str; 2] = ["sair da reunião", "leave meeting"];
/// Promise pill text shown beside a promise answer. `"promise"` also resolves through the game's
/// string table (ADR 0013).
const PROMISE_BADGE_LABELS: [&str; 2] = ["Promessa", "Promise"];

fn text_arg<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// A label as compared: lower case, without padding or a closing "!", and with curly apostrophes
/// folded to ASCII so "Let’s go" (U+2019) and "Let's go" match alike.
fn norm(text: &str) -> String {
    text.trim()
        .trim_end_matches(['!', '.', '…'])
        .replace(['\u{2018}', '\u{2019}'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Whether `text` reads as one of `labels` in any client language, ignoring a closing "!".
fn labelled_as(text: &str, labels: &[&str]) -> bool {
    let text = norm(text);
    localized(labels).iter().any(|label| norm(label) == text)
}

/// Whether `text` starts with one of `prefixes` as the client reads them, ignoring case.
fn starts_with_label(text: &str, prefixes: &[&str]) -> bool {
    let text = text.trim().to_lowercase();
    localized(prefixes)
        .iter()
        .any(|prefix| text.starts_with(prefix.as_str()))
}

/// Add `details` keys to an error without losing the ones it has.
fn with_extra(mut error: ToolError, extra: Vec<(&str, Value)>) -> ToolError {
    let mut details = match error.details.take().map(|details| *details) {
        Some(Value::Object(details)) => details,
        Some(other) => {
            let mut details = Map::new();
            details.insert("details".into(), other);
            details
        }
        None => Map::new(),
    };
    for (key, value) in extra {
        details.insert(key.into(), value);
    }
    error.with_details(Value::Object(details))
}

fn shown_named(name: &str) -> Result<Vec<Element>, ToolError> {
    shown(json!({ "name": name }))
}

fn first_named(name: &str) -> Result<Option<Element>, ToolError> {
    Ok(shown_named(name)?.into_iter().next())
}

fn exit_button_under(root_path: &str) -> Result<Option<(String, Element)>, ToolError> {
    let Some(container) =
        shown(json!({ "name": QUICK_CHAT_EXIT, "under": root_path, "limit": 2 }))?
            .into_iter()
            .next()
    else {
        return Ok(None);
    };
    Ok(
        shown(json!({ "type": "SIText", "under": container.path, "limit": 20 }))?
            .into_iter()
            .filter(|text| text.under(OPTION_BUTTON))
            .find_map(|text| {
                let label = strip_markup(text.text.as_deref()?).trim().to_string();
                (!label.is_empty()).then_some((label, text))
            }),
    )
}

/// Classify a `continue-text` exit control: an explicit closing label ("End Meeting", "Terminar
/// conversa", etc.) keeps its label so it counts as a clean end; generic exit text ("Sair da
/// reunião", "Leave Meeting", "Continue") is normalised to `"exit"` so completion is decided from
/// whether options remain and whether the origin inbox item resolved.
fn classify_continue_exit(exit: Element) -> (String, Element) {
    let label = exit
        .text
        .as_deref()
        .map(|text| strip_markup(text).trim().to_string())
        .filter(|label| !label.is_empty() && is_end_label(label))
        .unwrap_or_else(|| "exit".to_string());
    (label, exit)
}

/// The meeting card's exit and the label it reads: a card's [`QUICK_CHAT_EXIT`] closing button
/// ("Terminar conversa" / "End Chat" / "End Meeting"), or a meeting's `continue-text` ("Sair da
/// reunião" / "Leave Meeting"), checked inside the card before falling back to the title bar.
///
/// A quick chat is a card over another screen (the player report, the portal) whose own title bar
/// keeps a shown `continue-text`, so on [`QUICK_CHAT`] only its `ExitButtonsVisible`, looked up
/// under the card itself, counts as the exit; `continue-text` would leave the chat between rounds
/// and press the screen behind it.
fn meeting_exit(panel: &str) -> Result<Option<(String, Element)>, ToolError> {
    let card = shown(json!({ "name": panel, "limit": 2 }))?
        .into_iter()
        .next();
    if panel == QUICK_CHAT {
        return match card {
            Some(card) => exit_button_under(&card.path),
            None => Ok(None),
        };
    }
    if let Some(card) = card {
        if let Some((_, exit)) = exit_button_under(&card.path)? {
            return Ok(Some(classify_continue_exit(exit)));
        }
        if let Some(exit) = shown(json!({ "name": MEETING_EXIT, "under": card.path, "limit": 5 }))?
            .into_iter()
            .next()
        {
            return Ok(Some(classify_continue_exit(exit)));
        }
    }
    Ok(first_named(MEETING_EXIT)?.map(classify_continue_exit))
}

// ---------------------------------------------------------------------------------------------
// Where the game is
// ---------------------------------------------------------------------------------------------

/// What `game_state` says about a career, as the advance loop reads it.
#[derive(Clone, Debug, PartialEq)]
struct Flow {
    phase: String,
    state: Option<String>,
    processing: bool,
    panels: Vec<String>,
}

impl Flow {
    fn parse(state: &Value) -> Self {
        Self {
            phase: state["phase"].as_str().unwrap_or_default().to_string(),
            state: state["flow_state"].as_str().map(str::to_string),
            processing: state["is_processing"].as_bool().unwrap_or(false),
            panels: state["open_panels"]
                .as_array()
                .map(|panels| {
                    panels
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    fn read() -> Result<Self, ToolError> {
        Ok(Self::parse(&bridge::game_state()?))
    }

    fn in_state(&self, names: &[&str]) -> bool {
        self.state
            .as_deref()
            .is_some_and(|state| names.contains(&state))
    }
}

/// Why an advance ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// The asked number of Continue presses was made.
    MaxContinues,
    /// A match day: the lineup, the tactics or the match itself.
    MatchDay,
    /// A flow state this tool does not know how to leave.
    UnknownState,
    /// No career is open, or the game never settled.
    NotInGame,
}

impl Stop {
    fn code(self) -> &'static str {
        match self {
            Stop::MaxContinues => "max_continues",
            Stop::MatchDay => "match_day",
            Stop::UnknownState => "unknown_state",
            Stop::NotInGame => "not_in_game",
        }
    }
}

/// What to do next from a state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    /// The game is busy: read again.
    Wait,
    /// Press Continue once.
    Continue,
    /// Press the shown `continue-button` to leave the post-match `Results` state.
    Results,
    /// The inbox holds the game back.
    Messages,
    Stop(Stop),
}

/// The advance decision: pure, from the state read and the presses still allowed.
///
/// Continue is pressed only from `CanContinue` and never while the game processes or saves;
/// `Results` clears via the shown `continue-button`; the inbox states go to the message handling;
/// a match-day state or any state not named here stops the advance, because leaving it is another
/// tool's work.
fn decide(flow: &Flow, presses_left: u64) -> Move {
    match flow.phase.as_str() {
        "in_game" => {}
        "not_ready" => return Move::Wait,
        _ => return Move::Stop(Stop::NotInGame),
    }
    // A name can be absent or stale while Football Manager is still processing.
    if flow.processing {
        return Move::Wait;
    }
    let Some(state) = flow.state.as_deref() else {
        return Move::Stop(Stop::UnknownState);
    };
    if state == "Saving" {
        return Move::Wait;
    }
    if state == "CanContinue" {
        return if presses_left == 0 {
            Move::Stop(Stop::MaxContinues)
        } else {
            Move::Continue
        };
    }
    if state == RESULTS_STATE {
        return if presses_left == 0 {
            Move::Stop(Stop::MaxContinues)
        } else {
            Move::Results
        };
    }
    if MESSAGE_STATES.contains(&state) {
        Move::Messages
    } else if MATCH_STATES.contains(&state) {
        Move::Stop(Stop::MatchDay)
    } else {
        Move::Stop(Stop::UnknownState)
    }
}

// ---------------------------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------------------------

/// One inbox row, as `inbox_list` reports it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Message {
    pub(crate) index: i64,
    pub(crate) id: Option<String>,
    pub(crate) title: String,
    read: bool,
    can_respond: bool,
    responded: bool,
    /// The game's priority flag: the message that holds the calendar (an injury to decide on).
    priority: bool,
}

fn parse_messages(list: &Value) -> Vec<Message> {
    list["messages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .enumerate()
                .map(|(position, message)| Message {
                    index: message["index"].as_i64().unwrap_or(position as i64),
                    id: message["id"].as_str().map(str::to_string),
                    title: message["title"].as_str().unwrap_or_default().to_string(),
                    read: message["read"].as_bool().unwrap_or(false),
                    can_respond: message["can_respond"].as_bool().unwrap_or(false),
                    responded: message["responded"].as_bool().unwrap_or(false),
                    priority: message["priority"].as_bool().unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The inbox message with game id `id` as the inbox lists it now (title, body, responded), or
/// `None` once it is gone. Indices shift as messages arrive; the id does not.
/// The inbox message at `index`, as the list reads it: {id, title, body, responded}.
pub(crate) fn message_at(index: i64) -> Result<Option<Value>, ToolError> {
    let list = bridge::inbox_list(false, false)?;
    Ok(list["messages"]
        .as_array()
        .and_then(|messages| messages.iter().find(|message| message["index"] == index))
        .map(|message| {
            json!({"id": message["id"], "title": message["title"],
                "body": message["body"], "responded": message["responded"]})
        }))
}

pub(crate) fn message_by_id(id: &str) -> Result<Option<Value>, ToolError> {
    let list = bridge::inbox_list(false, false)?;
    Ok(list["messages"]
        .as_array()
        .and_then(|messages| messages.iter().find(|message| message["id"] == id))
        .map(|message| {
            json!({
                "index": message["index"],
                "title": message["title"],
                "body": message["body"],
                "responded": message["responded"],
            })
        }))
}

fn same_message(left: &Message, right: &Message) -> bool {
    match (&left.id, &right.id) {
        (Some(left), Some(right)) => left == right,
        _ => left.index == right.index,
    }
}

/// The messages waiting for an answer: ones that can be answered and were not, unread, or any
/// while the game says `NeedAction` or `PressConference` (the message holding it may have been
/// read: live 2026-12-01 a read press conference held the game while a trade offer was named).
fn respondable<'a>(messages: &'a [Message], state: &str) -> Vec<&'a Message> {
    messages
        .iter()
        .filter(|message| message.can_respond && !message.responded)
        .filter(|message| !message.read || ["NeedAction", PRESS_CONFERENCE].contains(&state))
        .collect()
}

/// Put first the blocker the game waits on: the priority message (an injury), then one that
/// needs a screen. Live (2026-12-01) a recruitment update with no silent answer was named while an
/// injury held the game.
fn order_blockers(blockers: &mut [Value], pending: &[&Message]) {
    let held = holding(pending).filter(|message| message.priority);
    blockers.sort_by_key(|found| {
        (
            held.is_none_or(|message| found["title"] != json!(message.title)),
            found["reason"] != json!(NEEDS_NAVIGATION),
        )
    });
}

/// The message that holds the game once every message is read: the priority one, else the first
/// still waiting. Live (2026-12-01) an injury ("Guilherme lesionado", priority) held it while a
/// recruitment update with nothing to answer was listed first.
fn holding<'a>(pending: &[&'a Message]) -> Option<&'a Message> {
    pending
        .iter()
        .find(|message| message.priority)
        .or_else(|| pending.first())
        .copied()
}

/// The message `game_inbox_open_action` opens: the one asked for, else the first unread one, else
/// the first one still waiting for an answer.
fn pick_message(messages: &[Message], index: Option<i64>) -> Option<usize> {
    match index {
        Some(index) => messages.iter().position(|message| message.index == index),
        None => messages
            .iter()
            .position(|message| !message.read)
            .or_else(|| {
                messages
                    .iter()
                    .position(|message| message.can_respond && !message.responded)
            }),
    }
}

const NO_OPTIONS: &str = "the inbox lists no response options for it; its action is on screen";
const NEEDS_NAVIGATION: &str =
    "none of its options can be answered silently; each needs a screen or a popup";
const AN_OFFER: &str = "it is an offer for one of your players: accepting or rejecting it is a decision, not a silent answer";
const AN_OUTGOING_BID_REPLY: &str = "it is a club's reply to your own transfer or loan offer: revise the bid, withdraw it, or leave it";
/// Live (2026-12-01) the first silent option was a refusal on every message the advance answered:
/// "Cancelar" on "Ennali certo no Stoke" cancelled an agreed sale, "Rejeitar todas as propostas
/// restantes", and "Rejeitar" to players asking to talk ("Holmes pede para discutir assuntos
/// pessoais", whose only silent option is that "Rejeitar"). So only the press conference is
/// answered without the caller.
const A_DECISION: &str =
    "it is a decision for the manager: its options change the squad, a deal or a player's mood";
/// The `inbox_options` action id for opening an incoming offer ("View Offer" / "Ver Prop.",
/// recorded live 2026-12-04).
const VIEW_OFFER_ACTION_ID: i64 = 6;
/// The `inbox_options` action id for "Interact with Board" / "Interagir com a Direcção",
/// recorded live 2026-12-08 on a club's reply to our own bid (#157).
const INTERACT_WITH_BOARD_ACTION_ID: i64 = 19;
/// Label-id fallback for the option that opens an incoming offer ("Ver Prop."): its message's
/// "Rejeitar" and "Aceitar" are silent replies (live 2026-12-01), which the first-silent rule
/// would otherwise send.
const VIEW_OFFER: &[&str] = &["Ver Prop.", "Ver Proposta"];
/// Label fallback for the board-interaction option on a club's reply to our own bid (#157).
const INTERACT_WITH_BOARD: &[&str] = &["Interagir com a Direcção", "Interact with Board"];
/// Label fallback for the withdraw option on a club's reply to our own bid (#157).
const WITHDRAW_OFFER: &[&str] = &["Desistir", "Withdraw", "Cancelar Proposta"];

/// Whether an inbox option opens an offer: by its game `action_id` first (ADR 0012 item 1),
/// falling back to its label ids for bridges or fixtures without `action_id`.
fn is_view_offer(option: &Value) -> bool {
    option["action_id"].as_i64() == Some(VIEW_OFFER_ACTION_ID)
        || option["label"]
            .as_str()
            .is_some_and(|label| starts_with_label(label, VIEW_OFFER))
}

fn is_interact_with_board(option: &Value) -> bool {
    option["action_id"].as_i64() == Some(INTERACT_WITH_BOARD_ACTION_ID)
        || option["label"]
            .as_str()
            .is_some_and(|label| starts_with_label(label, INTERACT_WITH_BOARD))
}

fn is_withdraw_offer(option: &Value) -> bool {
    option["label"]
        .as_str()
        .is_some_and(|label| starts_with_label(label, WITHDRAW_OFFER))
}

/// Whether an inbox message with "View Offer" is a club's reply to our own outgoing bid
/// (e.g. "Cervi: Rosario Central disponível para negociar" / "Rosario Central willing to discuss
/// deal for Cervi", #157) rather than an incoming offer for one of our players.
fn is_outgoing_bid_reply(options: &[Value]) -> bool {
    options.iter().any(is_view_offer)
        && (options.iter().any(is_interact_with_board) || options.iter().any(is_withdraw_offer))
}

/// What to do with one message's options.
#[derive(Debug, PartialEq)]
enum Plan {
    Answer { option_index: i64, label: String },
    Blocked(&'static str),
}

/// The option that opens a press conference ("Ir à Conferência de Imprensa", label id 12823 /
/// "Attend Press Conference"). It marks the message as one, whatever the flow state: live
/// (2026-12-01) the post-match conference held the game in `PressConference`, but the pre-match
/// one ("Conferência de imprensa de antevisão do jogo") came in `Messages`. Both listed "Enviar
/// Adjunto" as their only silent option.
const GO_TO_CONFERENCE: &[&str] = &["Ir à Conferência de Imprensa"];

/// Whether a message's options are a press conference's.
fn is_press_conference(options: &[Value]) -> bool {
    options.iter().any(|option| {
        option["label"]
            .as_str()
            .is_some_and(|label| starts_with_label(label, GO_TO_CONFERENCE))
    })
}

/// What to do with a message's options. Only a press conference is answered here, and only when
/// `conferences` is on, with its one silent option ("Enviar Adjunto"); any other message with
/// options is a decision left to the caller.
fn plan_answer(options: &[Value], conferences: bool) -> Plan {
    if options.is_empty() {
        return Plan::Blocked(NO_OPTIONS);
    }
    if is_outgoing_bid_reply(options) {
        return Plan::Blocked(AN_OUTGOING_BID_REPLY);
    }
    if options.iter().any(is_view_offer) {
        return Plan::Blocked(AN_OFFER);
    }
    let silent: Vec<&Value> = options
        .iter()
        .filter(|option| option["dispatchable"] == json!(true) && option["disabled"] != json!(true))
        .collect();
    match silent.as_slice() {
        [] => Plan::Blocked(NEEDS_NAVIGATION),
        [option] if conferences && is_press_conference(options) => Plan::Answer {
            option_index: option["index"].as_i64().unwrap_or_default(),
            label: option["label"].as_str().unwrap_or_default().to_string(),
        },
        _ => Plan::Blocked(A_DECISION),
    }
}

/// The blocker reported for the new decision at `at`, with every decision of the run listed.
fn decision_blocker(blockers: &[Value], at: usize) -> Value {
    let mut found = blockers[at].clone();
    found["others"] = json!(blockers.len() - 1);
    found["decisions"] = json!(decision_list(blockers));
    if let Some(found) = found.as_object_mut() {
        found.remove("new");
    }
    found
}

/// Every decision among the blockers: index, title and options, for the caller to weigh together.
fn decision_list(blockers: &[Value]) -> Vec<Value> {
    blockers
        .iter()
        .filter(|found| is_decision(found["reason"].as_str().unwrap_or_default()))
        .map(|found| json!({ "id": found["id"], "index": found["index"], "title": found["title"], "options": found["options"] }))
        .collect()
}

/// Whether the caller has an option to act on, including options that open a screen.
fn is_decision(reason: &str) -> bool {
    [
        A_DECISION,
        AN_OFFER,
        AN_OUTGOING_BID_REPLY,
        NEEDS_NAVIGATION,
    ]
    .contains(&reason)
}

fn open_meeting_panel(panels: &[String]) -> Option<String> {
    if let Some(known) = MEETING_PANELS
        .iter()
        .copied()
        .find(|&name| panels.iter().any(|panel| panel == name))
    {
        return Some(known.to_string());
    }
    panels
        .iter()
        .find(|panel| {
            panel.ends_with("MeetingDynamicCard")
                || panel.ends_with("SpeakToDynamicCard")
                || panel.contains("JobInterview")
                || panel.contains("InterviewDynamicCard")
        })
        .cloned()
}

/// The tool that owns a blocking screen already listed in `panels`, by panel name in any language.
fn open_screen_tool(panels: &[String]) -> Option<&'static str> {
    let open = |name: &str| panels.iter().any(|panel| panel == name);
    if open_meeting_panel(panels).is_some() {
        Some("game_meeting")
    } else if open(TACTIC_TOOL) {
        Some("game_tactic_create")
    } else if open(crate::game::recruitment::TRADE_TOOL) {
        Some("game_trade_offer")
    } else if open(SET_PIECES_TOOL) {
        Some("game_set_pieces_setup")
    } else if open(REGISTRATION_CARD) || open(super::registration::INTERNATIONAL) {
        Some("game_squad_register")
    } else if open(NUMBERS_TOOL) {
        Some("game_squad_numbers_set")
    } else {
        None
    }
}

/// The tool a blocking screen or message points at, or `None` when the first move is to open the
/// message's action.
///
/// A screen already open decides (by its name, in any language). Otherwise the message's title
/// and action labels are matched against the words of the induction messages seen so far
/// ("táctica", "bolas paradas", "plantel", "reunião" and their English forms): text, because a
/// closed message has no other anchor, so this is a hint and never a decision the flow acts on.
fn tool_for(panels: &[String], texts: &[&str]) -> Option<&'static str> {
    if let Some(tool) = open_screen_tool(panels) {
        return Some(tool);
    }
    let text = texts.join(" ").to_lowercase();
    let has = |words: &[&str]| {
        localized(words)
            .iter()
            .any(|word| text.contains(word.as_str()))
    };
    if panels.iter().any(|p| p == "ClubVisionNegotiationCard")
        || has(&["visão do clube", "visão e expectativas", "club vision"])
    {
        return Some("game_club_vision_negotiate");
    }
    if has(&[
        "propõe entrevista",
        "ir a entrevista",
        "rejeitar entrevista",
        "job interview",
        "attend interview",
        "decline interview",
        "interview offer",
    ]) {
        return Some("game_job_interview");
    }
    if has(&["expectativas da época", "season expectations"]) {
        return Some("game_season_expectations_set");
    }
    if has(&[
        "prémios colectivos",
        "squad bonuses",
        "collective win bonus",
    ]) {
        return Some("game_squad_bonuses_set");
    }
    if has(VIEW_OFFER)
        && (has(INTERACT_WITH_BOARD)
            || has(WITHDRAW_OFFER)
            || has(&[
                "disponível para negociar",
                "em negociações por",
                "willing to discuss",
                "deal negotiated",
            ]))
    {
        Some("game_transfer_offer")
    } else if has(VIEW_OFFER) || has(&["propõe troca"]) {
        Some("game_trade_offer")
    } else if has(&["bola parada", "bolas paradas", "set piece", "set-piece"]) {
        Some("game_set_pieces_setup")
    } else if has(&["táctic", "tactic"]) {
        Some("game_tactic_create")
    } else if has(&[
        "inscrição",
        "registration",
        "envia lista",
        "submit squad",
        "escolhas no plantel",
        "inscreve jogadores",
        "squad selection",
        "squad to be decided",
        "register players",
    ]) {
        // Before "plantel": a signing's "Inscrição do Plantel" and UEFA registration prompts
        // ("As escolhas no plantel", "inscreve jogadores para as próximas fases") are registrations.
        Some("game_squad_register")
    } else if has(&["numeração", "squad number"]) {
        Some("game_squad_numbers_set")
    } else if has(&[
        "plantel",
        "reuni",
        "meeting",
        "squad",
        "apresentar",
        "conhecer os jogadores",
        "meet the players",
    ]) {
        Some("game_meeting")
    } else {
        None
    }
}

/// The sentence that names what to call for a blocker.
fn blocker_next_step(tool: Option<&str>, panels: &[String], index: Option<i64>) -> String {
    let open_it = match index {
        Some(index) => format!("game_inbox_open_action with index {index}"),
        None => "game_inbox_open_action".to_string(),
    };
    let screen_open = |name: &str| panels.iter().any(|panel| panel == name);
    let trade_open = screen_open(crate::game::recruitment::TRADE_TOOL);
    match tool {
        Some(tool)
            if open_meeting_panel(panels).is_some()
                || screen_open(TACTIC_TOOL)
                || screen_open(SET_PIECES_TOOL)
                || screen_open(REGISTRATION_CARD)
                || screen_open(super::registration::INTERNATIONAL)
                || screen_open(NUMBERS_TOOL)
                || trade_open =>
        {
            format!("Call {tool}.")
        }
        // game_trade_offer opens the message itself.
        Some(tool @ "game_trade_offer") => match index {
            Some(index) => format!(
                "Call {tool} with index {index} to read the offer, then answer it with action accept or reject."
            ),
            None => format!("Call {tool} with the offer message's index (game_inbox_list)."),
        },
        Some("game_transfer_offer") => match index {
            Some(index) => format!(
                "Read message {index} (game_inbox_view), then call game_transfer_offer (passing entry such as \"Mudar Proposta de Transferência\" / \"Change Transfer Offer\" if editing from the player's menu) to revise your bid, game_transfer_offer_withdraw to withdraw it, or game_inbox_respond with Withdraw / Desistir only when asked."
            ),
            None => "Call game_transfer_offer to revise your bid, or game_transfer_offer_withdraw to withdraw it.".to_string(),
        },
        Some(tool) => format!("Call {open_it} to open the message's action, then {tool}."),
        None => format!(
            "Call {open_it} to open the message's action (it lists the actions when none is named), then continue with game_advance."
        ),
    }
}

fn option_summary(options: &[Value]) -> Vec<Value> {
    options
        .iter()
        .map(|option| {
            json!({
                "index": option["index"],
                "label": option["label"],
                "dispatchable": option["dispatchable"],
                "needs_navigation": option["needs_navigation"],
            })
        })
        .collect()
}

fn blocker(message: &Message, reason: &str, options: &[Value], panels: &[String]) -> Value {
    let labels: Vec<&str> = options
        .iter()
        .filter_map(|option| option["label"].as_str())
        .collect();
    let mut texts = vec![message.title.as_str()];
    texts.extend(labels);
    let tool = open_screen_tool(panels)
        .or_else(|| {
            if reason == AN_OUTGOING_BID_REPLY || is_outgoing_bid_reply(options) {
                Some("game_transfer_offer")
            } else if reason == AN_OFFER || options.iter().any(is_view_offer) {
                Some("game_trade_offer")
            } else {
                None
            }
        })
        .or_else(|| tool_for(&[], &texts));
    json!({
        "index": message.index,
        "id": message.id,
        "title": message.title,
        "reason": reason,
        "options": option_summary(options),
        "tool": tool,
        "next_step": next_step_for(reason, tool, panels, message.index),
    })
}

/// A blocker's next step: a decision says how to make it, anything else which tool to call.
fn next_step_for(reason: &str, tool: Option<&str>, panels: &[String], index: i64) -> String {
    if reason == A_DECISION {
        format!(
            "Decide it: read message {index} (game_inbox_view) and what it is about (game_player_read for the player, game_club_values, game_people), then answer with game_inbox_respond and one of its dispatchable options, or game_inbox_open_action for one that opens a screen (a talk, a contract), or ask the user first. Unanswered, it stops game_advance again only while the game waits on it; otherwise the game settles it, perhaps by its default."
        )
    } else {
        blocker_next_step(tool, panels, Some(index))
    }
}

/// The blocker with its index as the inbox lists it `now`. The index was read before the
/// messages were answered and marked read, and a message arriving meanwhile shifts the list: live
/// (2026-12-01) "Negócio de Lawrence Ennali cancelado" arrived at the top and the injury named as
/// message 0 was message 1. The message's id finds it again and stays in the reply.
fn reindexed(mut found: Value, now: &[Message], panels: &[String]) -> Value {
    if let Some(decisions) = found["decisions"].as_array_mut() {
        for decision in decisions {
            // The id stays: it is the stable handle game_trade_offer's message_id takes.
            let id = decision["id"].as_str().map(str::to_string);
            if let Some(message) = id
                .as_deref()
                .and_then(|id| now.iter().find(|row| row.id.as_deref() == Some(id)))
            {
                decision["index"] = json!(message.index);
            }
        }
    }
    let id = found["id"].as_str().map(str::to_string);
    let Some(message) = id.and_then(|id| now.iter().find(|row| row.id.as_deref() == Some(&id)))
    else {
        return found;
    };
    if found["index"] != json!(message.index) {
        found["index"] = json!(message.index);
        let tool = found["tool"].as_str().map(str::to_string);
        let reason = found["reason"].as_str().unwrap_or_default().to_string();
        found["next_step"] = json!(next_step_for(
            &reason,
            tool.as_deref(),
            panels,
            message.index
        ));
    }
    let others: Vec<String> = found["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|decision| decision["index"] != found["index"])
        .map(|decision| decision["index"].to_string())
        .collect();
    if !others.is_empty() {
        found["next_step"] = json!(format!(
            "{} Settle the other decisions too (messages {}, in decisions) before calling game_advance again: once read they no longer stop it.",
            found["next_step"].as_str().unwrap_or_default(),
            others.join(", ")
        ));
    }
    found
}

/// Press the title bar's continue button to open the inbox. Only in a message state, where that
/// button reads "Mensagens", "Próxima mensagem" or "Resposta necessária" and opens the inbox; from
/// `CanContinue` the same button advances the calendar, so any other state is refused. A press
/// conference opens the inbox by its tab instead.
fn open_inbox_with_button(step: &str) -> Result<(), ToolError> {
    if open_panels()?.iter().any(|panel| panel == INBOX) {
        return Ok(());
    }
    if panel_open(POST_MATCH_NEWS)? {
        return open_inbox_through_portal(step);
    }
    let flow = Flow::read()?;
    if !flow.in_state(&MESSAGE_STATES) {
        return open_inbox_through_portal(step);
    }
    if flow.in_state(&[PRESS_CONFERENCE]) {
        // From a screen other than the portal (a player's profile, live 2026-12-01) the tab event
        // opens nothing: the portal's messages tab still does.
        bridge::open_tab(Some(INBOX))?;
        if wait_for_panel_tries(step, INBOX, OPEN_TRIES).is_ok() {
            return Ok(());
        }
        return open_inbox_through_portal(step);
    }
    let button = wait_for(step, "the title bar's continue button appearing", || {
        first_named(CONTINUE_BUTTON)
    })?;
    press(&button)?;
    if wait_for_panel_tries(step, INBOX, OPEN_TRIES).is_ok() {
        return Ok(());
    }
    open_inbox_through_portal(step)
}

/// Leave `PostMatchNewsPanel` through its enabled continue button. Its `BackButton` is disabled
/// (live 2026-12-04, `flow_state: PressConference`), so pressing `BackButton` fails with
/// "the button is disabled"; the continue button closes the post-match news cleanly and returns
/// to the portal (or directly to the inbox).
fn leave_post_match_news(step: &str) -> Result<(), ToolError> {
    let button = wait_for(step, "the post-match news continue button", || {
        Ok(shown_named(CONTINUE_BUTTON)?
            .into_iter()
            .find(|button| button.enabled))
    })?;
    press(&button)?;
    wait_for_panel_closed(step, POST_MATCH_NEWS)
}

/// Open the inbox through the portal: leave `PostMatchNewsPanel` if it is on screen, then open
/// `PortalMessagesTool` via `SelectSubtabEvent` (`secondary_tabs`, ADR 0012 item 1). On older
/// bridges or full-screen views where the event does not open the inbox, fall back to the menu
/// bar's portal button (backing out via an enabled `BackButton` only when needed) and the
/// portal's messages tab.
fn open_inbox_through_portal(step: &str) -> Result<(), ToolError> {
    if panel_open(POST_MATCH_NEWS)? {
        leave_post_match_news(step)?;
        if panel_open(INBOX)? {
            return Ok(());
        }
    }
    let tried_event = if panel_open(PORTAL)? {
        if secondary_tabs::open_current_by_event(INBOX)? {
            return Ok(());
        }
        true
    } else {
        match secondary_tabs::open_by_event(PORTAL, INBOX) {
            Ok(true) => return Ok(()),
            Ok(false) => true,
            Err(error) if error.code == Code::NotConfirmed => false,
            Err(error) => return Err(error),
        }
    };
    if !panel_open(PORTAL)? {
        // The label, or the button itself when the menu bar shows icons only (from a player
        // report, live 2026-12-01: its TextVisible is hidden and no SIText is shown).
        let portal_button = || -> Result<Option<Element>, ToolError> {
            for kind in ["SIText", "SIButton"] {
                if let Some(button) = shown_under(PORTAL_BUTTON, kind)?
                    .into_iter()
                    .find(|element| element.under(MENU_BAR))
                {
                    return Ok(Some(button));
                }
            }
            Ok(None)
        };
        let mut button = portal_button()?;
        if button.is_none() {
            // A full-screen view (the team selection, live 2026-12-01) hides the menu bar behind
            // its own title bar; an enabled back button brings the menu bar back. Never press a
            // disabled BackButton (such as PostMatchNewsPanel's).
            if let Some(back) = shown_named(BACK_BUTTON)?
                .into_iter()
                .find(|back| back.enabled)
            {
                press(&back)?;
                button = wait_tries(step, "the menu bar coming back", 10, portal_button).ok();
            }
        }
        let button =
            button.ok_or_else(|| not_confirmed(step, "the menu bar shows no portal button"))?;
        press(&button)?;
        wait_for_panel(step, PORTAL)?;
    }
    if !tried_event && secondary_tabs::open_current_by_event(INBOX)? {
        return Ok(());
    }
    // A narrow window draws the portal without its messages tile (live 2026-12-01, the window
    // tiled beside another): the messages tab is then the second, after the overview.
    let heading = wait_tries(
        step,
        "the portal's messages tile showing its heading",
        OPEN_TRIES,
        || {
            Ok(shown_under(PORTAL_MESSAGES_TILE, "SIText")?
                .into_iter()
                .find(|element| element.under(HEADING) && element.under(PORTAL))
                .and_then(|element| element.text.map(|text| strip_markup(&text).to_lowercase())))
        },
    )
    .ok();
    let tabs = shown_under(SECONDARY_TABS, "SIText")?;
    let tab = match &heading {
        // The tile's heading is upper-cased, the tab's label is not.
        Some(heading) => tabs.into_iter().find(|element| {
            element
                .text
                .as_deref()
                .map(|text| strip_markup(text).to_lowercase())
                .as_deref()
                == Some(heading.as_str())
        }),
        None => tabs.into_iter().nth(1),
    }
    .ok_or_else(|| {
        not_confirmed(
            step,
            match &heading {
                Some(heading) => {
                    format!("no secondary tab reads {heading:?}, the messages tile's heading")
                }
                None => "the portal shows neither its messages tile nor a second tab".to_string(),
            },
        )
    })?;
    press(&tab)?;
    wait_for_panel(step, INBOX)
}

fn wait_responded(message: &Message) -> Result<(), ToolError> {
    wait_tries(
        "answer",
        &format!("the answer to {:?} showing in the inbox", message.title),
        ANSWER_TRIES,
        || {
            let list = parse_messages(&bridge::inbox_list(false, false)?);
            Ok(list
                .iter()
                .find(|row| same_message(row, message))
                .filter(|row| row.responded || !row.can_respond)
                .map(|_| ()))
        },
    )
}

/// The record of one advance, kept so a failure can still say what was done.
#[derive(Default)]
struct Run {
    log: Vec<Value>,
    presses: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// Answer the press conference that holds the game; leave every other message to the caller.
    PressConference,
    None,
}

enum Outcome {
    /// The game left the message state it was in, or an answer changed it.
    Moved,
    /// A message needs a screen: the blocker and the others behind it.
    Blocked(Value),
    /// A fresh, read-only snapshot with no index-changing action to reconcile.
    CurrentBlocker(Value),
}

/// Clear the inbox's hold on the calendar: send the assistant to a press conference, mark the rest
/// read. Stops with a blocker on a new decision, or when a message holding the game needs a screen
/// or an answer.
fn handle_messages(flow: &Flow, answer: Answer, run: &mut Run) -> Result<Outcome, ToolError> {
    let state = flow.state.clone().unwrap_or_default();
    // On the portal (including a sacked manager), a title-bar Continue is not
    // a route to the inbox. The lightweight listing works without a club. Prefer
    // an explicit interview hand-off without hydrating nine option chains or
    // opening the inbox, which could mark its focused decision read (#294).
    let portal_gate = state == "Messages"
        && flow.panels.iter().any(|panel| panel == PORTAL)
        && !flow.panels.iter().any(|panel| panel == INBOX);
    let list = if portal_gate {
        // This is a gate probe, not an explicit detailed inbox read: a busy
        // plugin should yield a retryable result, not four long retry windows.
        bridge::request("inbox_list", Default::default())?
    } else {
        bridge::inbox_list(true, false)?
    };
    let messages = parse_messages(&list);
    let pending = respondable(&messages, &state);
    if portal_gate {
        if let Some(message) = pending
            .iter()
            .find(|msg| tool_for(&[], &[&msg.title]) == Some("game_job_interview"))
        {
            return Ok(Outcome::CurrentBlocker(blocker(
                message,
                "an unanswered interview needs the manager's decision; nothing was marked read",
                &[],
                &flow.panels,
            )));
        }
        if pending.len() > 1 {
            // The UI can mark the focused item read on entry. Don't open it
            // over multiple unanswered decisions or spend the caller's whole
            // timeout fetching their option chains one by one.
            let mut found = blocker(
                pending[0],
                "multiple unanswered portal messages need inspection; no response was sent",
                &[],
                &flow.panels,
            );
            found["pending"] = json!(
                pending
                    .iter()
                    .map(|m| json!({"id":m.id,"index":m.index,"title":m.title}))
                    .collect::<Vec<_>>()
            );
            return Ok(Outcome::CurrentBlocker(found));
        }
        // A partial snapshot cannot establish that the unseen rows contain no
        // decisions. Don't mark the entire inbox read on that evidence.
        if list["partial"] == true {
            return Ok(Outcome::CurrentBlocker(json!({
                "reason":"The portal returned only part of the inbox; pending decisions cannot be ruled out.",
                "next_step":"Inspect the remaining inbox messages before advancing. Nothing was marked read."
            })));
        }
    }
    let mut blockers: Vec<Value> = Vec::new();
    let mut answered = 0;
    for listed in &pending {
        // An answer can add or remove rows, so the index from the first read may now name
        // another message: find this one again by its id before reading or answering it.
        let now = parse_messages(&bridge::inbox_list(false, false)?);
        let Some(message) = now
            .iter()
            .find(|row| same_message(row, listed))
            .filter(|row| row.can_respond && !row.responded)
        else {
            continue;
        };
        let reply = bridge::inbox_options(message.index, true)?;
        let options = reply["options"].as_array().cloned().unwrap_or_default();
        match plan_answer(&options, answer == Answer::PressConference) {
            Plan::Answer {
                option_index,
                label,
            } => {
                bridge::inbox_respond(message.index, option_index, true, true)?;
                wait_responded(message)?;
                run.log.push(json!({
                    "action": "answer",
                    "index": message.index,
                    "title": message.title,
                    "option_index": option_index,
                    "option": label,
                }));
                answered += 1;
            }
            Plan::Blocked(reason) => {
                let mut found = blocker(message, reason, &options, &flow.panels);
                found["new"] = json!(!listed.read);
                blockers.push(found);
            }
        }
    }
    for found in &blockers {
        run.log.push(json!({
            "action": "left_unanswered",
            "index": found["index"],
            "title": found["title"],
            "reason": found["reason"],
        }));
    }

    // Leave new decisions unread so an immediate retry still sees them.
    if let Some(at) = blockers.iter().position(|found| {
        found["new"] == json!(true) && is_decision(found["reason"].as_str().unwrap_or_default())
    }) {
        return Ok(Outcome::Blocked(decision_blocker(&blockers, at)));
    }
    if answered > 0 && !Flow::read()?.in_state(&MESSAGE_STATES) {
        return Ok(Outcome::Moved);
    }

    // Reports and staff recommendations without options can clear when read.
    if portal_gate {
        // Use the recorded parameterless inbox subtab event on the existing
        // portal. Never press Continue a second time in a message gate.
        let opened = secondary_tabs::open_current_within(INBOX, OPEN_TRIES)?;
        if Flow::read()?.state.as_deref() != Some(state.as_str()) {
            let action = if !messages.is_empty() && messages.iter().all(|message| message.read) {
                "all_read_already"
            } else {
                "inbox_gate_cleared"
            };
            run.log.push(json!({ "action": action }));
            return Ok(Outcome::Moved);
        }
        if !opened {
            return Ok(Outcome::CurrentBlocker(json!({
                "reason":"The portal's Messages tab did not open; no messages were marked read.",
                "next_step":"Inspect the pending messages with game_inbox_list, or open Messages on the portal. Do not send another Continue until the inbox gate clears."
            })));
        }
    } else {
        open_inbox_with_button("messages")?;
    }
    let button = wait_tries(
        "messages",
        "the mark-all-read control appearing",
        if portal_gate { OPEN_TRIES } else { WAIT_TRIES },
        || first_named(MARK_ALL_READ),
    )?;
    if button.enabled {
        press(&button)?;
        run.log.push(json!({ "action": "mark_all_read" }));
        for _ in 0..MARK_READ_TRIES {
            pause();
            if Flow::read()?.state.as_deref() != Some(state.as_str()) {
                return Ok(Outcome::Moved);
            }
        }
    } else {
        run.log.push(json!({ "action": "all_read_already" }));
        // Opening `PortalMessagesTool` itself marks the newly-focused message read and often
        // clears `Messages` -> `CanContinue` before we inspect `MARK_ALL_READ` (live 2026-12-06
        // right after `game_match_play`). Re-check flow state before blaming a non-blocking report.
        if Flow::read()?.state.as_deref() != Some(state.as_str()) {
            return Ok(Outcome::Moved);
        }
    }
    // Still held back: a message that needs a screen is the blocker, else what is left to answer.
    order_blockers(&mut blockers, &pending);
    if let Some(first) = blockers.first() {
        let mut first = first.clone();
        first["others"] = json!(blockers.len() - 1);
        first["decisions"] = json!(decision_list(&blockers));
        if let Some(found) = first.as_object_mut() {
            found.remove("new");
        }
        return Ok(Outcome::Blocked(first));
    }
    // Nothing to name: live (2026-12-01) the game still reported `Messages` just after a match day
    // and moved on a moment later, so give it the mark-read wait before calling it held.
    if pending.is_empty() {
        for _ in 0..MARK_READ_TRIES {
            pause();
            if Flow::read()?.state.as_deref() != Some(state.as_str()) {
                return Ok(Outcome::Moved);
            }
        }
    }
    Ok(Outcome::Blocked(match holding(&pending) {
        Some(message) => blocker(
            message,
            "it still waits for an answer after every message was marked read",
            &[],
            &flow.panels,
        ),
        None => json!({
            "index": null,
            "title": null,
            "reason": format!("the game still reports {state} after every message was marked read"),
            "options": [],
            "tool": null,
            "next_step": blocker_next_step(None, &flow.panels, None),
        }),
    }))
}

fn report(run: &Run, flow: &Flow, stopped: &str, blocker: Value, next_step: String) -> Value {
    json!({
        "stopped": stopped,
        "continues": run.presses,
        "log": run.log,
        "flow_state": flow.state,
        "is_processing": flow.processing,
        "phase": flow.phase,
        "open_panels": flow.panels,
        "blocker": blocker,
        "next_step": next_step,
    })
}

fn stop_next_step(stop: Stop, flow: &Flow) -> String {
    match stop {
        Stop::MaxContinues => {
            "Call game_advance again to play on, or game_save to keep this point.".to_string()
        }
        Stop::MatchDay => format!(
            "A match day is due (flow_state {}): call game_match_play to play it; game_quick_pick or game_lineup_set first if the lineup needs work.",
            flow.state.as_deref().unwrap_or("unknown")
        ),
        Stop::UnknownState => format!(
            "The game is in {:?}, which game_advance does not leave: call game_ui_find to see what it waits for.",
            flow.state
        ),
        Stop::NotInGame => format!(
            "game_state says phase {}: if a match is on screen (open_panels) call game_match_play, otherwise game_load_career.",
            flow.phase
        ),
    }
}

/// A `busy` stop for an inbox the game did not hand over in time, naming the read that failed.
fn late_inbox(run: &Run, error: &ToolError) -> ToolResult {
    let flow = Flow::read()?;
    let mut reply = report(
        run,
        &flow,
        "busy",
        Value::Null,
        "The game did not hand its inbox over in time: call game_state until is_processing is false, then game_advance again. Messages answered or marked read in this run are in log.".into(),
    );
    reply["inbox_error"] = json!(error.message);
    Ok(reply)
}

/// A busy period gets a single wall-clock budget, including bridge latency. On a
/// matchnight or season rollover poll at 400, 800, 1600, then 2000 ms; stop
/// after 120 seconds of continuous processing rather than guessing it has finished.
fn processing_delay(poll: u32, elapsed: Duration) -> Option<Duration> {
    let remaining = (SETTLE * 300).checked_sub(elapsed)?;
    if remaining.is_zero() {
        return None;
    }
    let delay = SETTLE * (1u32 << poll.min(3)).min(5);
    Some(remaining.min(delay))
}

fn advance_loop(max: u64, answer: Answer, run: &mut Run) -> ToolResult {
    let mut waits = 0u32;
    for _ in 0..MAX_PASSES {
        let mut flow = Flow::read()?;
        // Never scan the inbox/UI or spend an outer pass on an intermediate busy tick.
        // Feed the first settled observation straight into decide: it may be a blocker.
        if matches!(flow.phase.as_str(), "in_game" | "not_ready") && flow.processing {
            let since = Instant::now();
            let mut poll = 0u32;
            while matches!(flow.phase.as_str(), "in_game" | "not_ready") && flow.processing {
                let Some(delay) = processing_delay(poll, since.elapsed()) else {
                    return Ok(report(run, &flow, "busy", Value::Null,
                        "The game is still processing after the wait budget. No extra Continue was sent: check game_state before calling game_advance again.".into()));
                };
                std::thread::sleep(delay);
                poll = poll.saturating_add(1);
                flow = Flow::read()?;
            }
            waits = 0;
        }
        match decide(&flow, max - run.presses) {
            Move::Wait => {
                waits += 1;
                if waits > WAIT_TRIES {
                    return Ok(report(
                        run,
                        &flow,
                        "busy",
                        Value::Null,
                        "The game did not settle: check game_state before calling game_advance again.".into(),
                    ));
                }
                pause();
            }
            Move::Continue => {
                waits = 0;
                let reply = match bridge::continue_game(1, true) {
                    Ok(reply) => reply,
                    // The plugin gives a dispatched cycle ten seconds to settle; a long day (a
                    // match round, the transfer window) takes longer. The press happened: the
                    // loop's next read waits for the processing to end.
                    Err(error) if error.message.contains("did not settle") => {
                        json!({ "flow_state": null, "stopped_reason": "still_processing" })
                    }
                    Err(error) => return Err(error),
                };
                run.presses += 1;
                run.log.push(json!({
                    "action": "continue",
                    "n": run.presses,
                    "flow_state": reply["flow_state"],
                    "stopped_reason": reply["stopped_reason"],
                }));
            }
            Move::Results => {
                waits = 0;
                let button = shown_named(CONTINUE_BUTTON)?
                    .into_iter()
                    .find(|button| button.enabled);
                let Some(button) = button else {
                    return Ok(report(
                        run,
                        &flow,
                        Stop::UnknownState.code(),
                        Value::Null,
                        stop_next_step(Stop::UnknownState, &flow),
                    ));
                };
                press(&button)?;
                let moved = poll_for(MARK_READ_TRIES, || {
                    let now = Flow::read()?;
                    Ok(
                        (now.processing || now.state.as_deref() != Some(RESULTS_STATE))
                            .then_some(now),
                    )
                })?;
                run.presses += 1;
                run.log.push(json!({
                    "action": "continue_results",
                    "n": run.presses,
                    "flow_state": moved.as_ref().and_then(|f| f.state.as_deref()),
                }));
                if moved.is_none() {
                    let now = Flow::read()?;
                    return Ok(report(
                        run,
                        &now,
                        "stalled",
                        Value::Null,
                        "The Results state stayed active after pressing continue-button: call game_state and game_ui_find to see what it waits for.".into(),
                    ));
                }
            }
            Move::Messages => {
                waits = 0;
                let outcome = match handle_messages(&flow, answer, run) {
                    // The game did not hand its inbox over even after the reads were repeated:
                    // it is busy, not stuck. What this pass did is in the log.
                    Err(error) if bridge::inbox_late(&error) => {
                        return late_inbox(run, &error);
                    }
                    other => other?,
                };
                if let Outcome::CurrentBlocker(found) = outcome {
                    let next_step = found["next_step"].as_str().unwrap_or_default().to_string();
                    return Ok(report(run, &flow, "blocked", found, next_step));
                }
                if let Outcome::Blocked(found) = outcome {
                    // A late re-read keeps the blocker found as it was rather than losing it.
                    let found = match bridge::inbox_list(false, false) {
                        Ok(list) => reindexed(found, &parse_messages(&list), &flow.panels),
                        Err(error) if bridge::inbox_late(&error) => found,
                        Err(error) => return Err(error),
                    };
                    let next_step = found["next_step"].as_str().unwrap_or_default().to_string();
                    return Ok(report(run, &flow, "blocked", found, next_step));
                }
            }
            Move::Stop(stop) => {
                return Ok(report(
                    run,
                    &flow,
                    stop.code(),
                    Value::Null,
                    stop_next_step(stop, &flow),
                ));
            }
        }
    }
    let flow = Flow::read()?;
    Ok(report(
        run,
        &flow,
        "stalled",
        Value::Null,
        "The advance made no lasting progress: call game_state and game_ui_find to see what the game waits for.".into(),
    ))
}

/// The `game_advance` tool: press Continue up to `days_or_times` times, clearing the inbox on the
/// way, and stop where the game needs a decision this tool does not take.
pub fn advance(arguments: &Value) -> ToolResult {
    let max = arguments
        .get("days_or_times")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_PRESSES)
        .clamp(1, MAX_PRESSES);
    let answer = match text_arg(arguments, "answer").unwrap_or("press_conference") {
        "press_conference" => Answer::PressConference,
        "none" => Answer::None,
        other => {
            return Err(ToolError::invalid(
                format!("answer {other:?} is not press_conference or none"),
                "Pass answer press_conference (the default) or none. first_silent is gone: it answered decisions on its own (it cancelled an agreed sale); answer those with game_inbox_respond.",
            ));
        }
    };
    let mut run = Run::default();
    advance_loop(max, answer, &mut run).map_err(|error| {
        let (continues, log) = (run.presses, run.log.clone());
        with_extra(
            error,
            vec![("continues", json!(continues)), ("log", json!(log))],
        )
    })
}

// ---------------------------------------------------------------------------------------------
// Opening a message's action
// ---------------------------------------------------------------------------------------------

/// The headline that shows `title`: equal ignoring case and padding first, then one containing
/// the other (the list may cut a long title).
fn find_headline(headlines: &[Element], title: &str) -> Option<usize> {
    let want = title.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    let texts: Vec<String> = headlines
        .iter()
        .map(|headline| strip_markup(headline.text.as_deref().unwrap_or_default()))
        .collect();
    position(&texts, title).or_else(|| {
        texts.iter().position(|text| {
            let text = text.trim().to_lowercase();
            !text.is_empty() && (text.contains(&want) || want.contains(&text))
        })
    })
}

/// The action buttons the open message offers: the `Title` texts of the action bar plus any
/// `GenericDropdown` (`SelectionField`) triggers inside `ActionBar` (e.g. "Confirmar datas da
/// pré-época"), in screen order.
fn action_titles(elements: &[Element]) -> Vec<Element> {
    elements
        .iter()
        .filter(|element| {
            element.shown
                && ACTION_BARS.iter().any(|bar| element.under(bar))
                && (element.name.as_deref() == Some(ACTION_TITLE)
                    || (element.under("SelectionField") && element.under("GenericDropdown")))
                && element
                    .text
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty())
        })
        .cloned()
        .collect()
}

fn read_actions() -> Result<Vec<Element>, ToolError> {
    let mut actions = action_titles(&find(json!({ "type": "SIText", "name": ACTION_TITLE }))?);
    // Also include any `GenericDropdown` (`SelectionField`) trigger sitting in `ActionBar`
    // alongside or instead of plain `Title` buttons (e.g. pre-season dates, pitch dimensions).
    let dropdowns: Vec<Element> = find(json!({ "name": "SelectionField", "limit": 40 }))?
        .into_iter()
        .filter(|el| {
            el.shown && el.under("GenericDropdown") && ACTION_BARS.iter().any(|b| el.under(b))
        })
        .collect();
    for dd in dropdowns {
        for txt in shown(json!({ "type": "SIText", "under": dd.path, "limit": 5 }))? {
            if txt.text.as_deref().is_some_and(|t| !t.trim().is_empty())
                && !actions.iter().any(|a| a.path == txt.path)
            {
                actions.push(txt);
            }
        }
    }
    Ok(actions)
}

fn action_labels(actions: &[Element]) -> Vec<String> {
    actions
        .iter()
        .filter_map(|action| action.text.clone())
        .collect()
}

/// The headlines of the inbox screen itself. The portal's overview shows a copy of the list
/// (live 2026-12-01, under `PortalScreen`) whose rows open nothing, so only the headlines under the
/// `PortalMessagesTool` panel element count.
fn inbox_headlines() -> Result<Vec<Element>, ToolError> {
    let Some(panel) = find(json!({ "name": INBOX, "type": "Panel" }))?
        .into_iter()
        .next()
    else {
        return Ok(Vec::new());
    };
    shown(json!({ "name": HEADLINE, "under": panel.path }))
}

/// Open the inbox: leave `PostMatchNewsPanel` if open, then try the portal's `SelectSubtabEvent`
/// for `PortalMessagesTool`, falling back to the primary tab event, the title-bar button in a
/// message state, or the portal's messages tab.
fn open_inbox() -> Result<(), ToolError> {
    // The panel can be listed open while the portal's overview is what shows: the list on screen
    // decides, not open_panels.
    if !inbox_headlines()?.is_empty() {
        return Ok(());
    }
    if panel_open(POST_MATCH_NEWS)? {
        leave_post_match_news("inbox")?;
        if !inbox_headlines()?.is_empty() {
            return Ok(());
        }
    }
    let event_opened = if panel_open(INBOX)? {
        if !panel_open(PORTAL)? {
            bridge::open_tab(Some(PORTAL))?;
            let _ = wait_for_panel_tries("inbox", PORTAL, OPEN_TRIES);
        }
        panel_open(PORTAL)? && secondary_tabs::open_current_by_event(INBOX)?
    } else {
        match secondary_tabs::open_by_event(PORTAL, INBOX) {
            Ok(opened) => opened,
            Err(error) if error.code == Code::NotConfirmed => false,
            Err(error) => return Err(error),
        }
    };
    if event_opened
        && wait_tries("inbox", "the message list showing", OPEN_TRIES, || {
            Ok((!inbox_headlines()?.is_empty()).then_some(()))
        })
        .is_ok()
    {
        return Ok(());
    }
    bridge::open_tab(Some(INBOX))?;
    if wait_tries("inbox", "the message list showing", OPEN_TRIES, || {
        Ok((!inbox_headlines()?.is_empty()).then_some(()))
    })
    .is_ok()
    {
        return Ok(());
    }
    match wait_for_panel_tries("inbox", INBOX, OPEN_TRIES) {
        Err(error) if error.code == Code::NotConfirmed => open_inbox_with_button("inbox"),
        other => other,
    }
}

/// Where a page of headlines sits in the inbox list: the start whose titles run as the page's do.
/// One title can be ambiguous (two "Lista de Dispensados da MLS" a week apart), a run of them
/// rarely is; of several fits the one nearest `near` wins.
fn page_start(page: &[Element], messages: &[Message], near: usize) -> Option<usize> {
    if page.is_empty() || page.len() > messages.len() {
        return None;
    }
    (0..=messages.len() - page.len())
        .filter(|&start| {
            page.iter()
                .zip(&messages[start..])
                .all(|(headline, message)| {
                    find_headline(std::slice::from_ref(headline), &message.title).is_some()
                })
        })
        .min_by_key(|&start| start.abs_diff(near))
}

/// The headline of `messages[position]` on the inbox screen. The list is virtualised: it draws a
/// window of rows, in the inbox's order, so the window is placed by its run of titles and the
/// list scrolled until it holds the row.
fn locate_headline(messages: &[Message], position: usize) -> Result<Element, ToolError> {
    let title = &messages[position].title;
    let missing = || {
        not_confirmed(
            "message",
            format!("message {title:?} is not among the headlines the inbox shows"),
        )
        .next("Call game_ui_find with name MessageHeadline to see the list, or scroll it with game_ui_set_value.")
    };
    let page = wait_for("message", "the message list showing", || {
        let headlines = inbox_headlines()?;
        Ok((!headlines.is_empty()).then_some(headlines))
    })?;
    let Some(start) = page_start(&page, messages, 0) else {
        // The list on screen does not run as the inbox does (a filter tab): the title decides.
        return find_headline(&page, title)
            .map(|row| page[row].clone())
            .ok_or_else(missing);
    };
    if let Some(row) = position.checked_sub(start).and_then(|row| page.get(row)) {
        return Ok(row.clone());
    }
    let scroll = scroll_of(&page[0])?.ok_or_else(missing)?;
    let max = bridge::ui_set_value(&scroll, json!(0))?["max"]
        .as_f64()
        .unwrap_or(0.0)
        .max(0.0);
    // A first guess in proportion, then a page at a time towards the row.
    let mut offset = max * position as f64 / messages.len().max(1) as f64;
    for _ in 0..HEADLINE_SCROLLS {
        bridge::ui_set_value(&scroll, json!(offset))?;
        pause();
        let page = inbox_headlines()?;
        let start = page_start(&page, messages, position).ok_or_else(missing)?;
        let next = if position < start {
            (offset - SCROLL_STEP).max(0.0)
        } else if position >= start + page.len() {
            (offset + SCROLL_STEP).min(max)
        } else {
            return Ok(page[position - start].clone());
        };
        if next == offset {
            break;
        }
        offset = next;
    }
    Err(missing())
}

/// Open one message in the inbox screen: the one at `index`, else the first unread one, else the
/// first waiting for an answer. Returns it and its action buttons (none for a message without).
pub(crate) fn open_message(index: Option<i64>) -> Result<(Message, Vec<Element>), ToolError> {
    let messages = parse_messages(&bridge::inbox_list(false, false)?);
    let position = pick_message(&messages, index).ok_or_else(|| {
        ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            match index {
                Some(index) => format!("the inbox has no message with index {index}"),
                None => {
                    "the inbox holds no unread message and none waiting for an answer".to_string()
                }
            },
            "Call game_inbox_list and pass the index of the message to open.",
        )
    })?;

    let message = messages[position].clone();
    open_inbox()?;
    let headline = &locate_headline(&messages, position)?;
    let item = shown_named(NEWS_ITEM_BUTTON)?
        .into_iter()
        .find(|button| button.contains(headline));
    press(item.as_ref().unwrap_or(headline))?;
    pause();

    let actions = wait_tries(
        "message",
        "the message's action buttons showing",
        OPEN_TRIES,
        || {
            let actions = read_actions()?;
            Ok((!actions.is_empty()).then_some(actions))
        },
    );
    let actions = match actions {
        Ok(actions) => actions,
        Err(error) if error.code == Code::NotConfirmed => Vec::new(),
        Err(error) => return Err(error),
    };
    Ok((message, actions))
}

/// The `game_inbox_open_action` tool: open one message in the inbox and press one of its action
/// buttons, the ones the silent answer cannot reach (`needs_navigation`).
/// A confirmation dialog: its title, its question, and its two buttons' texts.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Dialog {
    pub(crate) title: Option<String>,
    pub(crate) question: Option<String>,
    pub(crate) yes: Option<Element>,
    pub(crate) no: Option<Element>,
}

/// Read a [`CONFIRM_DIALOG`] from the texts under it. Live (2026-12-01, "Usar equipa sugerida" on
/// a team selection recommendation): `dialog-title` and `dialog-description` hold the title and
/// the question, and the buttons' `text` sit under `si-visible-primary` ("Sim") and
/// `si-visible-secondary` ("Não").
pub(crate) fn parse_dialog(texts: &[Element]) -> Option<Dialog> {
    let plain = |name: &str| {
        texts
            .iter()
            .find(|text| text.shown && text.name.as_deref() == Some(name))
            .and_then(|text| text.text.as_deref().map(strip_markup))
    };
    let button = |frame: &str| {
        texts
            .iter()
            .find(|text| {
                text.shown
                    && text.under(frame)
                    && text
                        .text
                        .as_deref()
                        .is_some_and(|label| !strip_markup(label).trim().is_empty())
            })
            .cloned()
    };
    let dialog = Dialog {
        title: plain(DIALOG_TITLE),
        question: plain(DIALOG_QUESTION),
        yes: button(DIALOG_YES),
        no: button(DIALOG_NO),
    };
    (dialog.yes.is_some() || dialog.no.is_some()).then_some(dialog)
}

/// The button of a [`CONFIRM_DIALOG`] that confirms (`confirm`) or declines, from the texts under
/// it: the primary or secondary button, whatever it reads, so the answer is the same in every
/// client language. A dialog drawn without those frames falls back to the button's label.
pub(crate) fn dialog_button(texts: &[Element], confirm: bool) -> Option<Element> {
    const YES: [&str; 6] = ["ok", "confirmar", "confirm", "sim", "yes", "continuar"];
    const NO: [&str; 4] = ["não", "no", "cancelar", "cancel"];
    let dialog = parse_dialog(texts);
    let framed = dialog.and_then(|d| if confirm { d.yes } else { d.no });
    framed.or_else(|| {
        let labels: &[&str] = if confirm { &YES } else { &NO };
        texts
            .iter()
            .find(|text| {
                text.shown
                    && text
                        .text
                        .as_deref()
                        .is_some_and(|t| crate::game::labels::is_label(&strip_markup(t), labels))
            })
            .cloned()
    })
}

/// Answer the confirmation dialog a press opened: its primary button when `confirm`, else its
/// secondary one. Returns what it asked and the answer given.
pub(crate) fn answer_dialog(confirm: bool) -> Result<Value, ToolError> {
    let mut saw_other = false;
    let dialog = wait_for(
        "action",
        "the confirmation dialog binding its buttons",
        || {
            let Some(root) = find(json!({ "name": CONFIRM_DIALOG }))?
                .into_iter()
                .find(|element| element.name.as_deref() == Some(CONFIRM_DIALOG))
            else {
                return Ok(None);
            };
            let Some(dialog) =
                parse_dialog(&shown(json!({ "type": "SIText", "under": root.path }))?)
            else {
                return Ok(None);
            };
            let wanted = if confirm { &dialog.yes } else { &dialog.no };
            if wanted.is_some() {
                Ok(Some(dialog))
            } else {
                saw_other = true;
                Ok(None)
            }
        },
    )
    .map_err(|error| {
        if saw_other && error.code == Code::NotConfirmed {
            not_confirmed(
                "action",
                if confirm {
                    "the confirmation dialog shows no button to confirm with"
                } else {
                    "the confirmation dialog shows no button to decline with"
                },
            )
        } else {
            error
        }
    })?;
    let button = if confirm { &dialog.yes } else { &dialog.no };
    let button = button.as_ref().ok_or_else(|| {
        not_confirmed(
            "action",
            if confirm {
                "the confirmation dialog shows no button to confirm with"
            } else {
                "the confirmation dialog shows no button to decline with"
            },
        )
    })?;
    press(button)?;
    wait_for("action", "the confirmation dialog closing", || {
        Ok((!open_panels()?.iter().any(|panel| panel == CONFIRM_DIALOG)).then_some(()))
    })?;
    Ok(json!({
        "title": dialog.title,
        "question": dialog.question,
        "answer": button.text.as_deref().map(strip_markup),
        "confirmed": confirm,
    }))
}

pub fn inbox_open_action(arguments: &Value) -> ToolResult {
    let index = arguments.get("index").and_then(Value::as_i64);
    let (message, actions) = open_message(index)?;
    let labels = action_labels(&actions);
    let panels_before = open_panels()?;

    let want = text_arg(arguments, "action");
    let want_choice = text_arg(arguments, "choice");
    let dialog_accept = arguments
        .get("dialog_accept")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let chosen = match want {
        Some(want) => {
            Some(position(&labels, want).ok_or_else(|| invalid_choice("action", want, &labels))?)
        }
        None if labels.len() == 1 => Some(0),
        None => None,
    };
    let Some(chosen) = chosen else {
        return Ok(json!({
            "pressed": null,
            "message": { "index": message.index, "title": message.title },
            "actions": labels,
            "open_panels": panels_before,
            "next_step": if labels.is_empty() {
                "The message shows no action button: call game_inbox_options for its silent responses, or game_advance."
            } else {
                "Call game_inbox_open_action again with action set to one of the listed actions."
            },
        }));
    };

    let is_dropdown =
        actions[chosen].under("SelectionField") && actions[chosen].under("GenericDropdown");
    press(&actions[chosen])?;
    pause();

    if is_dropdown {
        let floating = wait_for("action", "the inbox dropdown menu opening", || {
            Ok(find(json!({ "name": "FloatingElement", "limit": 5 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
                .map(|el| el.path))
        })?;
        let items: Vec<Element> =
            shown(json!({ "type": "SIText", "under": floating, "limit": 40 }))?
                .into_iter()
                .filter(|el| el.text.as_deref().is_some_and(|t| !t.trim().is_empty()))
                .collect();
        let choice_labels: Vec<String> = items
            .iter()
            .filter_map(|el| el.text.as_deref().map(strip_markup))
            .collect();
        let Some(want_choice) = want_choice else {
            return Ok(json!({
                "pressed": labels[chosen],
                "message": { "index": message.index, "title": message.title },
                "actions": labels,
                "dropdown_choices": choice_labels,
                "open_panels": open_panels()?,
                "opened": [],
                "dialog": Value::Null,
                "next_step": "Call game_inbox_open_action again with action and choice set to one of dropdown_choices.",
            }));
        };
        let picked_idx = position(&choice_labels, want_choice).or_else(|| {
            want_choice
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|&i| i < items.len())
        });
        let Some(picked_idx) = picked_idx else {
            return Err(invalid_choice("choice", want_choice, &choice_labels));
        };
        press(&items[picked_idx])?;
        pause();
        let panels = open_panels()?;
        return Ok(json!({
            "pressed": labels[chosen],
            "choice_selected": choice_labels[picked_idx],
            "message": { "index": message.index, "title": message.title },
            "actions": labels,
            "dropdown_choices": choice_labels,
            "open_panels": panels,
            "opened": [],
            "dialog": Value::Null,
            "next_step": "The dropdown choice was selected: continue with game_advance.",
        }));
    }
    let panels = wait_for("action", "the screen changing after the press", || {
        let panels = open_panels()?;
        if panels != panels_before {
            return Ok(Some(panels));
        }
        let now = action_labels(&read_actions()?);
        Ok((now != labels).then_some(panels))
    })?;
    let mut panels = panels;
    let mut dialog = Value::Null;
    if panels.iter().any(|panel| panel == CONFIRM_DIALOG)
        && !panels_before.iter().any(|panel| panel == CONFIRM_DIALOG)
    {
        dialog = answer_dialog(dialog_accept)?;
        panels = open_panels()?;
    }
    let opened: Vec<&String> = panels
        .iter()
        .filter(|panel| !panels_before.contains(panel))
        .collect();
    let texts = [message.title.as_str(), labels[chosen].as_str()];
    let tool = tool_for(&panels, &texts);
    Ok(json!({
        "pressed": labels[chosen],
        "message": { "index": message.index, "title": message.title },
        "actions": labels,
        "open_panels": panels,
        "opened": opened,
        "dialog": dialog,
        "next_step": match tool {
            Some(tool) => format!("Call {tool}."),
            None if !dialog.is_null() && opened.is_empty() => "The action is done: continue with game_advance, or game_match_play on match day.".to_string(),
            None => "Call game_state to see the screen the action opened.".to_string(),
        },
    }))
}

// ---------------------------------------------------------------------------------------------
// Team meeting
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct Opt {
    /// Position among all the options on screen, across groups.
    index: usize,
    label: String,
    path: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Group {
    title: Option<String>,
    options: Vec<Opt>,
}

/// A path as numbers, so `0/10` sorts after `0/9`, as the tree does.
fn path_key(path: &str) -> Vec<u32> {
    path.split('/')
        .map(|segment| segment.parse().unwrap_or(u32::MAX))
        .collect()
}

/// Sort titles and options into tree order and deal each option to the nearest title before it.
/// Options before any title (or with no title at all) form one untitled group.
fn group_options(titles: &[(String, String)], options: &[(String, String)]) -> Vec<Group> {
    let mut entries: Vec<(Vec<u32>, bool, &str, &str)> = titles
        .iter()
        .map(|(path, text)| (path_key(path), true, path.as_str(), text.as_str()))
        .chain(
            options
                .iter()
                .map(|(path, text)| (path_key(path), false, path.as_str(), text.as_str())),
        )
        .collect();
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let mut groups: Vec<Group> = Vec::new();
    let mut index = 0;
    for (_, is_title, path, text) in entries {
        if is_title {
            groups.push(Group {
                title: Some(text.to_string()),
                options: Vec::new(),
            });
            continue;
        }
        if groups.is_empty() {
            groups.push(Group {
                title: None,
                options: Vec::new(),
            });
        }
        if let Some(group) = groups.last_mut() {
            group.options.push(Opt {
                index,
                label: text.to_string(),
                path: path.to_string(),
            });
            index += 1;
        }
    }
    groups.retain(|group| !group.options.is_empty());
    groups
}

fn flat(groups: &[Group]) -> Vec<&Opt> {
    groups.iter().flat_map(|group| &group.options).collect()
}

/// One meeting choice: an option's position on screen (0-based, across groups) or its label.
#[derive(Clone, Debug, PartialEq)]
enum Choice {
    Index(usize),
    Label(String),
}

fn parse_choices(arguments: &Value) -> Result<Option<Vec<Choice>>, ToolError> {
    let Some(values) = arguments.get("choices").and_then(Value::as_array) else {
        return Ok(None);
    };
    values
        .iter()
        .enumerate()
        .map(|(round, value)| match value {
            Value::Number(number) => number.as_u64().map(|n| Choice::Index(n as usize)),
            Value::String(label) if !label.trim().is_empty() => {
                Some(Choice::Label(label.clone()))
            }
            _ => None,
        }
        .ok_or_else(|| {
            ToolError::invalid(
                format!("choices[{round}] is {value}, not an option number or a label"),
                "Pass each choice as an option's number (0 is the first) or its label as the game shows it.",
            )
        }))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// Result of matching a caller's [`Choice`] against the options currently displayed on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ChoiceMatch {
    Matched(usize),
    NotFound,
    Ambiguous(Vec<String>),
}

/// Resolve `choice` against `labels`:
/// - `Choice::Index(i)` matches `i` when in range.
/// - `Choice::Label(s)` matches (1) an exact normalized label first, then (2) a unique
///   case-insensitive normalized substring, returning [`ChoiceMatch::Ambiguous`] listing all
///   matched labels if more than one option matches.
fn resolve_choice(choice: &Choice, labels: &[String]) -> ChoiceMatch {
    match choice {
        Choice::Index(index) => {
            if *index < labels.len() {
                ChoiceMatch::Matched(*index)
            } else {
                ChoiceMatch::NotFound
            }
        }
        Choice::Label(label) => {
            let want = norm(label);
            if want.is_empty() {
                return ChoiceMatch::NotFound;
            }
            if let Some(idx) = labels.iter().position(|candidate| norm(candidate) == want) {
                return ChoiceMatch::Matched(idx);
            }
            let matches: Vec<(usize, &String)> = labels
                .iter()
                .enumerate()
                .filter(|(_, candidate)| norm(candidate).contains(&want))
                .collect();
            match matches.as_slice() {
                [(idx, _)] => ChoiceMatch::Matched(*idx),
                [] => ChoiceMatch::NotFound,
                many => ChoiceMatch::Ambiguous(many.iter().map(|(_, s)| (*s).clone()).collect()),
            }
        }
    }
}

fn resolve_choice_or_err(
    choice: &Choice,
    labels: &[String],
    round: usize,
    transcript: &[Value],
) -> Result<usize, ToolError> {
    let want = match choice {
        Choice::Index(index) => format!("option {index}"),
        Choice::Label(label) => label.clone(),
    };
    let step = format!("round {}", round + 1);
    match resolve_choice(choice, labels) {
        ChoiceMatch::Matched(idx) => Ok(idx),
        ChoiceMatch::NotFound => Err(with_extra(
            invalid_choice(&step, &want, labels),
            vec![("transcript", json!(transcript))],
        )),
        ChoiceMatch::Ambiguous(matched) => Err(with_extra(
            ToolError::invalid(
                format!(
                    "{step}: {want:?} matches {} options ({}); pass a more specific substring, the exact label, or a 0-based index",
                    matched.len(),
                    matched.join(", ")
                ),
                "Pass a 0-based option index, an exact label, or a unique substring matching only one option.",
            )
            .with_details(json!({
                "step": step,
                "matched": matched,
                "options": labels,
            })),
            vec![("transcript", json!(transcript))],
        )),
    }
}

fn is_end_label(label: &str) -> bool {
    labelled_as(label, &MEETING_END)
}

fn is_leave_label(label: &str) -> bool {
    labelled_as(label, &MEETING_LEAVE)
}

/// Fallback key when the bridge snapshot does not include explicit button elements: estimate the
/// nearest `StandardButton` path from the named-ancestor list.
fn option_button_key(text: &Element) -> Option<String> {
    let pos = text.ancestors.iter().position(|a| a == OPTION_BUTTON)?;
    let segs: Vec<&str> = text.path.split('/').collect();
    let keep = segs.len().saturating_sub(pos + 1);
    (keep > 0).then(|| segs[..keep].join("/"))
}

/// Resolve the enclosing option button's path for `text`: prefer actual
/// `SpeakToMeetingAnswerActionButton` or `StandardButton` nodes from the UI tree (which remain
/// exact even when unnamed intermediate `VisualElement` wrappers sit between the button and its
/// `SIText`s), falling back to [`option_button_key`] when only text nodes were returned.
fn resolve_option_button_key(
    text: &Element,
    answer_buttons: &[Element],
    standard_buttons: &[Element],
) -> Option<String> {
    if let Some(btn) = answer_buttons
        .iter()
        .filter(|btn| btn.contains(text))
        .max_by_key(|btn| btn.path.len())
    {
        return Some(btn.path.clone());
    }
    if let Some(btn) = standard_buttons
        .iter()
        .filter(|btn| btn.contains(text))
        .max_by_key(|btn| btn.path.len())
    {
        return Some(btn.path.clone());
    }
    option_button_key(text)
}

/// Collapse multiple `text` elements inside the same option button (such as a `"Promessa"`
/// badge beside the real choice text) to the single longest label per button, in tree order.
fn dedup_meeting_options(
    candidates: Vec<(Option<String>, String, String)>,
) -> Vec<(String, String)> {
    let mut out: Vec<(Option<String>, String, String)> = Vec::new();
    for (btn_key, path, label) in candidates {
        if let Some(key) = btn_key.as_deref()
            && let Some(existing) = out.iter_mut().find(|(k, _, _)| k.as_deref() == Some(key))
        {
            if label.chars().count() > existing.2.chars().count() {
                existing.1 = path;
                existing.2 = label;
            }
            continue;
        }
        out.push((btn_key, path, label));
    }
    out.into_iter()
        .map(|(_, path, label)| (path, label))
        .collect()
}

fn is_badge_marker(name: &str) -> bool {
    let marker = name.to_ascii_lowercase();
    marker == "badge"
        || marker.starts_with("badge-")
        || marker.starts_with("badge_")
        || marker.ends_with("badge")
        || marker.ends_with("-badge")
        || marker.ends_with("_badge")
        || marker.contains("-badge-")
        || marker.contains("_badge_")
        || marker.contains("promisebadge")
        || marker.contains("promise-badge")
        || marker.contains("promise_badge")
        || marker == "staffpreference"
        || marker.ends_with("staffpreference")
}

/// A badge may share an option button or have its own `StandardButton` wrapper. It never acquires
/// an option index, even if its real sibling ("OK", "Sim") is shorter or lives under a different
/// wrapper.
fn is_meeting_badge(text: &Element, label: &str) -> bool {
    if text.under(STAFF_PREFERENCE) {
        return true;
    }
    if text
        .name
        .iter()
        .chain(&text.ancestors)
        .chain(&text.classes)
        .any(|name| is_badge_marker(name))
    {
        return true;
    }
    let clean = strip_markup(label);
    let clean = clean.trim().trim_end_matches(':').trim();
    labelled_as(clean, &PROMISE_BADGE_LABELS)
}

fn meeting_containers(panel: &str) -> Result<(Option<String>, Vec<Element>), ToolError> {
    let card_path = shown(json!({ "name": panel, "limit": 2 }))?
        .into_iter()
        .next()
        .map(|card| card.path);
    let mut containers = Vec::new();
    if let Some(ref root) = card_path {
        containers.extend(shown(json!({
            "name": MEETING_OPTIONS,
            "under": root,
            "limit": FIND_LIMIT,
        }))?);
        containers.extend(shown(json!({
            "name": MEETING_SUB_ACTIONS,
            "under": root,
            "limit": FIND_LIMIT,
        }))?);
    } else {
        containers = shown_named(MEETING_OPTIONS)?;
        // Always inspect SubActions as well (used by PlayerAndAgentMeetingDynamicCard,
        // BoardMeetingDynamicCard, job interviews, and some TeamSpeakToDynamicCard rounds).
        containers.extend(shown_named(MEETING_SUB_ACTIONS)?);
    }
    Ok((card_path, containers))
}

/// The options on the meeting card now, grouped under their titles.
fn read_meeting(panel: &str) -> Result<Vec<Group>, ToolError> {
    let mut titles = Vec::new();
    let mut raw_options = Vec::new();
    let mut seen = BTreeSet::new();
    let (card_path, containers) = meeting_containers(panel)?;
    for container in containers {
        let answer_buttons = shown(json!({
            "name": MEETING_ANSWER_BUTTON,
            "under": container.path,
            "limit": FIND_LIMIT,
        }))?;
        let standard_buttons = shown(json!({
            "name": OPTION_BUTTON,
            "under": container.path,
            "limit": FIND_LIMIT,
        }))?;
        for text in shown(json!({ "type": "SIText", "under": container.path, "limit": 200 }))? {
            let Some(label) = text.text.clone().filter(|label| !label.trim().is_empty()) else {
                continue;
            };
            if text.name.as_deref() == Some(GROUP_TITLE) {
                if seen.insert(text.path.clone()) {
                    titles.push((text.path.clone(), label));
                }
            } else if text.name.as_deref() == Some(OPTION_TEXT)
                && text.under(OPTION_BUTTON)
                && !text.under(QUICK_CHAT_EXIT)
                && text.enabled
                && !is_meeting_badge(&text, &label)
                && seen.insert(text.path.clone())
            {
                let key = resolve_option_button_key(&text, &answer_buttons, &standard_buttons);
                raw_options.push((key, text.path.clone(), label));
            }
        }
    }
    // Fallback for large 13+ player TeamSpeakToDynamicCard / interview cards where container queries
    // miss SpeakToMeetingAnswerActionButton nodes: scan answer buttons directly.
    if raw_options.is_empty() {
        let buttons = match card_path.as_deref() {
            Some(root) => shown(json!({
                "name": MEETING_ANSWER_BUTTON,
                "under": root,
                "limit": FIND_LIMIT,
            }))?,
            None => shown_named(MEETING_ANSWER_BUTTON)?,
        };
        for btn in buttons {
            for text in shown(json!({ "type": "SIText", "under": btn.path, "limit": 20 }))? {
                let Some(label) = text.text.clone().filter(|label| !label.trim().is_empty()) else {
                    continue;
                };
                if !seen.insert(text.path.clone()) {
                    continue;
                }
                if (text.name.as_deref() == Some(OPTION_TEXT) || text.under(OPTION_BUTTON))
                    && !text.under(QUICK_CHAT_EXIT)
                    && text.enabled
                    && !is_meeting_badge(&text, &label)
                {
                    raw_options.push((Some(btn.path.clone()), text.path.clone(), label));
                }
            }
        }
    }
    let options = dedup_meeting_options(raw_options);
    Ok(group_options(&titles, &options))
}

/// Read the latest speaker / question lines displayed on the open meeting, quick-chat, or
/// job-interview card. Quick-chat and player/agent cards relax the length floor so short agent
/// names, roles (e.g. `"Lee's agent"`), and compact demand values (e.g. `"€43.5K p/w"`) are kept.
pub(crate) fn read_meeting_prompts(panel: &str) -> Result<Vec<String>, ToolError> {
    let Some(root) = shown(json!({ "name": panel, "limit": 2 }))?
        .into_iter()
        .next()
    else {
        return Ok(Vec::new());
    };
    let quick_chat_like = panel == QUICK_CHAT || panel == PLAYER_MEETING;
    let mut lines = Vec::new();
    for text in shown(json!({ "type": "SIText", "under": root.path, "limit": 80 }))? {
        if text.under(MEETING_OPTIONS)
            || text.under(MEETING_SUB_ACTIONS)
            || text.under(OPTION_BUTTON)
            || text.under(QUICK_CHAT_EXIT)
            || text.name.as_deref() == Some(CLOSE_BUTTON)
            || text.under(CLOSE_BUTTON)
        {
            continue;
        }
        let Some(raw) = text.text.as_deref() else {
            continue;
        };
        let cleaned = strip_markup(raw).trim().to_string();
        let keep = if quick_chat_like {
            cleaned.chars().count() >= 2 && cleaned.chars().any(char::is_alphanumeric)
        } else {
            cleaned.len() >= 12
        };
        if keep && !lines.contains(&cleaned) {
            lines.push(cleaned);
        }
    }
    Ok(lines)
}

fn groups_json(groups: &[Group]) -> Vec<Value> {
    groups
        .iter()
        .map(|group| {
            json!({
                "title": group.title,
                "options": group.options.iter().map(|option| json!({
                    "index": option.index,
                    "label": option.label,
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn active_meeting_panel() -> Result<Option<String>, ToolError> {
    Ok(open_meeting_panel(&open_panels()?))
}

/// What the meeting card shows.
enum Card {
    Closed,
    Options(Vec<Group>),
    /// No options, only the exit.
    Exit,
}

/// Read the card, giving the next set of options a few polls to appear.
fn read_card(panel: &str) -> Result<Card, ToolError> {
    let mut exit_only_reads = 0;
    for attempt in 0..OPTION_TRIES {
        if !panel_open(panel)? {
            return Ok(Card::Closed);
        }
        let groups = read_meeting(panel)?;
        if !groups.is_empty() {
            return Ok(Card::Options(groups));
        }
        if let Some((exit_label, _)) = meeting_exit(panel)? {
            // An explicit closing button (QuickChat's ExitButtonsVisible or an "End Meeting"
            // label) is unambiguous. A generic title-bar exit persists between rounds, so give
            // the next options a chance to bind before treating it as the sole remaining action.
            if exit_label != "exit" || panel == QUICK_CHAT {
                return Ok(Card::Exit);
            }
            exit_only_reads += 1;
            if attempt + 1 == OPTION_TRIES && exit_only_reads >= 3 {
                return Ok(Card::Exit);
            }
        } else {
            exit_only_reads = 0;
        }
        pause();
    }
    Err(not_confirmed(
        "meeting",
        "the meeting shows neither options nor an exit",
    ))
}

/// Locate the meeting's end option, sole leave option (after at least one round), or panel exit
/// control. Returns `Ok(None)` specifically when no end/exit control exists; propagates any bridge
/// error immediately.
fn find_meeting_end(
    panel: &str,
    groups: &[Group],
    round: usize,
    left_by_choice: bool,
) -> Result<Option<(String, Element, bool)>, ToolError> {
    let can_conclude = round > 0 && !left_by_choice;
    let options = flat(groups);
    let end = options
        .iter()
        .copied()
        .find(|option| is_end_label(&option.label));
    let sole_leave = (end.is_none()
        && can_conclude
        && !options.is_empty()
        && options.iter().all(|option| is_leave_label(&option.label)))
    .then(|| options[0]);
    match end.or(sole_leave) {
        Some(option) => Ok(Some((
            option.label.clone(),
            Element::parse(&json!({ "path": option.path, "shown": true })),
            can_conclude,
        ))),
        None => match meeting_exit(panel)? {
            Some((label, exit)) => {
                let terminal = can_conclude && label != "exit";
                Ok(Some((label, exit, terminal)))
            }
            None => Ok(None),
        },
    }
}

/// Close the card: the end option when it is on screen, a sole leave option when no dialogue
/// choices remain after at least one round, or the card's exit otherwise. Returns the closing
/// label and whether that control itself proves a clean terminal finish.
fn end_meeting(
    panel: &str,
    groups: &[Group],
    round: usize,
    left_by_choice: bool,
) -> Result<(String, bool), ToolError> {
    let Some((label, element, terminal)) = find_meeting_end(panel, groups, round, left_by_choice)?
    else {
        return Err(not_confirmed(
            "meeting",
            "the meeting offers neither an end option nor an exit",
        ));
    };
    press(&element)?;
    pause();
    wait_for_panel_closed("meeting", panel)?;
    Ok((label, terminal))
}

/// Pending inbox message(s) snapshotted when the meeting opened over the inbox.
enum InboxOrigin {
    None,
    /// Exactly one pending actionable row: authoritative on whether a generic exit resolved it.
    Single(String),
    /// Multiple pending actionable rows: any one flipping to resolved confirms completion.
    Multiple(Vec<String>),
}

fn snapshot_inbox_origin(opening_panels: &[String], meeting_panel: &str) -> InboxOrigin {
    if !opening_panels.iter().any(|panel| panel == INBOX) || meeting_panel == QUICK_CHAT {
        return InboxOrigin::None;
    }
    let Ok(list) = bridge::inbox_list(false, false) else {
        return InboxOrigin::None;
    };
    if list["partial"] == true {
        return InboxOrigin::None;
    }
    let mut ids: Vec<String> = parse_messages(&list)
        .into_iter()
        .filter(|m| m.can_respond && !m.responded)
        .filter_map(|m| m.id)
        .collect();
    match ids.len() {
        0 => InboxOrigin::None,
        1 => InboxOrigin::Single(ids.remove(0)),
        _ => InboxOrigin::Multiple(ids),
    }
}

fn message_resolved(message: &Value) -> bool {
    message["responded"].as_bool() == Some(true) || message["can_respond"].as_bool() == Some(false)
}

fn check_inbox_resolution(origin: &InboxOrigin) -> Option<bool> {
    match origin {
        InboxOrigin::None => None,
        InboxOrigin::Single(id) => {
            let Ok(list) = bridge::inbox_list(false, false) else {
                return Some(false);
            };
            if list["partial"] == true {
                return Some(false);
            }
            let resolved = list["messages"]
                .as_array()
                .and_then(|messages| messages.iter().find(|m| m["id"] == id.as_str()))
                .is_some_and(message_resolved);
            Some(resolved)
        }
        InboxOrigin::Multiple(ids) => {
            let Ok(list) = bridge::inbox_list(false, false) else {
                return Some(false);
            };
            if list["partial"] == true {
                return Some(false);
            }
            let any_resolved = list["messages"].as_array().is_some_and(|messages| {
                ids.iter().any(|id| {
                    messages
                        .iter()
                        .find(|m| m["id"] == id.as_str())
                        .is_some_and(message_resolved)
                })
            });
            Some(any_resolved)
        }
    }
}

/// The `game_meeting` tool: hold the team or player/agent meeting that is open, round by round.
///
/// Supports `TeamSpeakToDynamicCard` (team meetings), `PlayerAndAgentMeetingDynamicCard`
/// (1-on-1 player/agent meetings opened from the inbox), `BoardMeetingDynamicCard`, and
/// `QuickChatDynamicCard` (quick chats such as asking an agent about availability). Each round picks `choices[round]`, or
/// the first option when none is given; after the last given choice, or after [`MAX_ROUNDS`]
/// rounds, the meeting is ended with its end option or its exit and the closing is confirmed.
/// With no `choices` the meeting runs on first options until the game itself offers the end.
pub fn meeting(arguments: &Value) -> ToolResult {
    let choices = parse_choices(arguments)?;
    let list_only = arguments["list_only"].as_bool().unwrap_or(false);
    let opening_panels = open_panels()?;
    let Some(meeting_panel) = open_meeting_panel(&opening_panels) else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "no meeting is open (none of {MEETING}, {PLAYER_MEETING}, {BOARD_MEETING}, or {QUICK_CHAT} is in open_panels)"
            ),
            "Open it with game_inbox_open_action (the message's meeting action), then call game_meeting.",
        ));
    };
    if list_only {
        let card = read_card(&meeting_panel)?;
        let groups = match &card {
            Card::Options(groups) => groups_json(groups),
            _ => Vec::new(),
        };
        let prompts = read_meeting_prompts(&meeting_panel)?;
        return Ok(json!({
            "listed": true,
            "open": true,
            "panel": meeting_panel,
            "prompts": prompts,
            "exit_only": matches!(card, Card::Exit),
            "groups": groups,
            "next_step": "Call game_meeting with choices, one option number or label per round.",
        }));
    }

    // Correlate pending actionable inbox rows by stable id, never index.
    // The same exit button dismisses both an answered meeting and an unfinished one.
    let origin = snapshot_inbox_origin(&opening_panels, &meeting_panel);
    let mut transcript: Vec<Value> = Vec::new();
    let mut round = 0usize;
    let mut left_by_choice = false;
    let (ended_with, mut concluded) = loop {
        let groups = match read_card(&meeting_panel)? {
            Card::Closed => break (None, round > 0 && !left_by_choice),
            Card::Exit => {
                let (end, end_terminal) = end_meeting(&meeting_panel, &[], round, left_by_choice)?;
                let terminal = end_terminal || (round > 0 && !left_by_choice);
                break (Some(end), terminal);
            }
            Card::Options(groups) => groups,
        };
        let explicit_done = choices.as_ref().is_some_and(|given| round >= given.len());
        if explicit_done || round >= MAX_ROUNDS {
            let (end, terminal) = end_meeting(&meeting_panel, &groups, round, left_by_choice)?;
            break (Some(end), terminal);
        }
        let prompts = read_meeting_prompts(&meeting_panel)?;
        let options = flat(&groups);
        let labels: Vec<String> = options.iter().map(|option| option.label.clone()).collect();
        let choice = choices
            .as_ref()
            .and_then(|given| given.get(round).cloned())
            .unwrap_or(Choice::Index(0));
        let picked = resolve_choice_or_err(&choice, &labels, round, &transcript)?;
        let option = options[picked];
        let has_dialogue_options = options
            .iter()
            .any(|candidate| !is_leave_label(&candidate.label) && !is_end_label(&candidate.label));
        left_by_choice = is_leave_label(&option.label) && (round == 0 || has_dialogue_options);
        let group = groups.iter().find(|group| {
            group
                .options
                .iter()
                .any(|candidate| candidate.index == option.index)
        });
        transcript.push(json!({
            "round": round + 1,
            "prompts": prompts,
            "groups": groups_json(&groups),
            "chosen": {
                "index": option.index,
                "label": option.label,
                "group": group.and_then(|group| group.title.clone()),
            },
        }));
        let before: Vec<(&str, &str)> = options
            .iter()
            .map(|option| (option.path.as_str(), option.label.as_str()))
            .collect();
        press(&Element::parse(
            &json!({ "path": option.path, "shown": true }),
        ))?;
        pause();
        wait_for("meeting", "the meeting moving on after the choice", || {
            if !panel_open(&meeting_panel)? {
                return Ok(Some(()));
            }
            let now = read_meeting(&meeting_panel)?;
            let after: Vec<(&str, &str)> = flat(&now)
                .into_iter()
                .map(|option| (option.path.as_str(), option.label.as_str()))
                .collect();
            let exit = after.is_empty() && meeting_exit(&meeting_panel)?.is_some();
            Ok((exit || (!after.is_empty() && after != before)).then_some(()))
        })
        .map_err(|error| with_extra(error, vec![("transcript", json!(transcript))]))?;
        round += 1;
    };
    wait_for_panel_closed("meeting", &meeting_panel)
        .map_err(|error| with_extra(error, vec![("transcript", json!(transcript))]))?;
    if ended_with.as_deref() == Some("exit") && round > 0 && !left_by_choice {
        match &origin {
            InboxOrigin::None => {}
            InboxOrigin::Single(_) => {
                if let Some(resolved) = check_inbox_resolution(&origin) {
                    concluded = resolved;
                }
            }
            InboxOrigin::Multiple(_) => {
                // Multiple pending inbox rows are ambiguous: they can veto a tentative
                // Card::Exit conclusion on error/partial/unresolved read-back, but must never
                // upgrade an early exit taken while dialogue options remained on screen.
                if concluded && let Some(resolved) = check_inbox_resolution(&origin) {
                    concluded = resolved;
                }
            }
        }
    }
    let ended_with = if concluded && ended_with.as_deref() == Some("exit") {
        Some("completed".into())
    } else {
        ended_with
    };
    Ok(json!({
        "closed": true,
        "concluded": concluded,
        "panel": meeting_panel,
        "rounds": round,
        "ended_with": ended_with,
        "transcript": transcript,
        "open_panels": open_panels()?,
        "next_step": if concluded {
            "Call game_advance to carry on; the meeting is over."
        } else {
            "The meeting closed without confirmed completion. Check game_inbox_list; if its message still waits, open it again with game_inbox_open_action."
        },
    }))
}

/// Step through an already-open meeting or quick-chat card (`QuickChatDynamicCard`,
/// `PlayerAndAgentMeetingDynamicCard`, `TeamSpeakToDynamicCard`, `BoardMeetingDynamicCard`) for
/// `choices` (0-based index or label substring), capturing prompts and remaining options AFTER the
/// final choice so caller tools like `game_agent_interact` never lose the agent's reply. When
/// `close_after` is true (or only exit remains), closes the card cleanly and confirms it closed.
pub(crate) fn meeting_interact(choices: &[Value], close_after: bool) -> ToolResult {
    let opening_panels = open_panels()?;
    let Some(meeting_panel) = open_meeting_panel(&opening_panels) else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "no meeting or quick chat is open (none of {MEETING}, {PLAYER_MEETING}, {BOARD_MEETING}, or {QUICK_CHAT} is in open_panels)"
            ),
            "Open the conversation first, then call game_agent_interact or game_meeting.",
        ));
    };

    let parsed_choices: Vec<Choice> = if choices.is_empty() {
        Vec::new()
    } else {
        parse_choices(&json!({ "choices": choices }))?.unwrap_or_default()
    };

    let mut transcript: Vec<Value> = Vec::new();
    let mut round = 0usize;
    let mut left_by_choice = false;

    for choice in &parsed_choices {
        let groups = match read_card(&meeting_panel)? {
            Card::Closed => {
                return Ok(json!({
                    "open": false,
                    "closed": true,
                    "concluded": round > 0 && !left_by_choice,
                    "panel": meeting_panel,
                    "rounds": round,
                    "ended_with": Value::Null,
                    "transcript": transcript,
                    "final_prompts": [],
                    "groups": [],
                }));
            }
            Card::Exit => {
                let final_prompts = read_meeting_prompts(&meeting_panel)?;
                let (end, end_terminal) = end_meeting(&meeting_panel, &[], round, left_by_choice)?;
                return Ok(json!({
                    "open": false,
                    "closed": true,
                    "concluded": end_terminal || (!left_by_choice && (round > 0 || is_end_label(&end))),
                    "panel": meeting_panel,
                    "rounds": round,
                    "ended_with": end,
                    "transcript": transcript,
                    "final_prompts": final_prompts,
                    "groups": [],
                }));
            }
            Card::Options(groups) => groups,
        };
        let prompts = read_meeting_prompts(&meeting_panel)?;
        let options = flat(&groups);
        let labels: Vec<String> = options.iter().map(|o| o.label.clone()).collect();
        let picked = resolve_choice_or_err(choice, &labels, round, &transcript)?;
        let option = options[picked];
        let has_dialogue_options = options
            .iter()
            .any(|candidate| !is_leave_label(&candidate.label) && !is_end_label(&candidate.label));
        left_by_choice = is_leave_label(&option.label) && (round == 0 || has_dialogue_options);
        let group = groups.iter().find(|group| {
            group
                .options
                .iter()
                .any(|candidate| candidate.index == option.index)
        });
        transcript.push(json!({
            "round": round + 1,
            "prompts": prompts,
            "groups": groups_json(&groups),
            "chosen": {
                "index": option.index,
                "label": option.label,
                "group": group.and_then(|g| g.title.clone()),
            },
        }));
        let before: Vec<(&str, &str)> = options
            .iter()
            .map(|o| (o.path.as_str(), o.label.as_str()))
            .collect();
        press(&Element::parse(
            &json!({ "path": option.path, "shown": true }),
        ))?;
        pause();
        wait_for("meeting", "the meeting moving on after the choice", || {
            if !panel_open(&meeting_panel)? {
                return Ok(Some(()));
            }
            let now = read_meeting(&meeting_panel)?;
            let after: Vec<(&str, &str)> = flat(&now)
                .into_iter()
                .map(|o| (o.path.as_str(), o.label.as_str()))
                .collect();
            let exit = after.is_empty() && meeting_exit(&meeting_panel)?.is_some();
            Ok((exit || (!after.is_empty() && after != before)).then_some(()))
        })
        .map_err(|error| with_extra(error, vec![("transcript", json!(transcript))]))?;
        round += 1;
    }

    match read_card(&meeting_panel)? {
        Card::Closed => Ok(json!({
            "open": false,
            "closed": true,
            "concluded": round > 0 && !left_by_choice,
            "panel": meeting_panel,
            "rounds": round,
            "ended_with": Value::Null,
            "transcript": transcript,
            "final_prompts": [],
            "groups": [],
        })),
        Card::Exit => {
            let final_prompts = read_meeting_prompts(&meeting_panel)?;
            if close_after || round > 0 {
                let (end, end_terminal) = end_meeting(&meeting_panel, &[], round, left_by_choice)?;
                Ok(json!({
                    "open": false,
                    "closed": true,
                    "concluded": end_terminal || (!left_by_choice && (round > 0 || is_end_label(&end))),
                    "panel": meeting_panel,
                    "rounds": round,
                    "ended_with": end,
                    "transcript": transcript,
                    "final_prompts": final_prompts,
                    "groups": [],
                }))
            } else {
                Ok(json!({
                    "open": true,
                    "closed": false,
                    "concluded": false,
                    "panel": meeting_panel,
                    "rounds": round,
                    "ended_with": Value::Null,
                    "transcript": transcript,
                    "final_prompts": final_prompts,
                    "groups": [],
                }))
            }
        }
        Card::Options(groups) => {
            let final_prompts = read_meeting_prompts(&meeting_panel)?;
            let remaining = groups_json(&groups);
            if close_after {
                let (end, concluded) =
                    match find_meeting_end(&meeting_panel, &groups, round, left_by_choice)? {
                        Some((label, element, terminal)) => {
                            press(&element)?;
                            pause();
                            wait_for_panel_closed("meeting", &meeting_panel)?;
                            (label, terminal)
                        }
                        None => {
                            let card = shown(json!({ "name": meeting_panel, "limit": 2 }))?
                                .into_iter()
                                .next()
                                .ok_or_else(|| {
                                    not_confirmed("meeting", "quick chat panel not found for close")
                                })?;
                            let close_btn = shown(
                                json!({ "type": "SIButton", "under": card.path, "limit": 40 }),
                            )?
                            .into_iter()
                            .find(|b| {
                                b.enabled
                                    && (b.name.as_deref() == Some(CLOSE_BUTTON)
                                        || b.under(CLOSE_BUTTON))
                            })
                            .ok_or_else(|| {
                                not_confirmed(
                                    "meeting",
                                    "neither end option nor close-button found",
                                )
                            })?;
                            press(&close_btn)?;
                            pause();
                            wait_for_panel_closed("meeting", &meeting_panel)?;
                            // Closing early via close-button while dialogue options remain is
                            // an abort/dismissal, not a concluded conversation.
                            (CLOSE_BUTTON.to_string(), false)
                        }
                    };
                Ok(json!({
                    "open": false,
                    "closed": true,
                    "concluded": concluded,
                    "panel": meeting_panel,
                    "rounds": round,
                    "ended_with": end,
                    "transcript": transcript,
                    "final_prompts": final_prompts,
                    "groups": remaining,
                }))
            } else {
                Ok(json!({
                    "open": true,
                    "closed": false,
                    "concluded": false,
                    "panel": meeting_panel,
                    "rounds": round,
                    "ended_with": Value::Null,
                    "transcript": transcript,
                    "final_prompts": final_prompts,
                    "groups": remaining,
                }))
            }
        }
    }
}

fn uncertain_interview() -> ToolError {
    ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        "no stable, unambiguous pending interview decline option; no response sent",
        "Inspect game_inbox_list and game_inbox_options before making any decision.",
    )
}

/// Inbox indexes can move. Do not infer identity or pending state from array order.
fn pending_interview(index: i64) -> Result<(String, String), ToolError> {
    let list = bridge::inbox_list(false, false)?;
    let messages = list["messages"]
        .as_array()
        .ok_or_else(uncertain_interview)?;
    let mut matching = messages.iter().filter(|m| m["index"] == index);
    let message = matching.next().ok_or_else(uncertain_interview)?;
    let id = message["id"].as_str().ok_or_else(uncertain_interview)?;
    let title = message["title"].as_str().ok_or_else(uncertain_interview)?;
    let headline = crate::game::labels::norm(title);
    if list["partial"] != false
        || matching.next().is_some()
        || id.trim().is_empty()
        || !["propõe entrevista", "job interview", "interview offer"]
            .iter()
            .any(|key| headline.contains(key))
        || messages.iter().filter(|m| m["id"] == id).count() != 1
        || message["can_respond"] != true
        || message["responded"] != false
    {
        return Err(uncertain_interview());
    }
    Ok((id.to_string(), title.to_string()))
}

fn interview_decline(index: i64) -> Result<(i64, Value), ToolError> {
    let reply = bridge::inbox_options(index, true)?;
    let options = reply["options"]
        .as_array()
        .ok_or_else(uncertain_interview)?;
    let mut matching = options.iter().enumerate().filter(|(_, o)| {
        let label = crate::game::labels::norm(o["label"].as_str().unwrap_or_default());
        matches!(label.as_str(), "rejeitar entrevista" | "decline interview")
    });
    let (position, decline) = matching.next().ok_or_else(uncertain_interview)?;
    let option = decline["index"].as_i64().ok_or_else(uncertain_interview)?;
    if reply["index"] != index
        || reply["can_respond"] != true
        || reply["responded"] != false
        || reply.get("note") != Some(&Value::Null)
        || matching.next().is_some()
        // The plugin enumerates response rows in dispatch order.
        || usize::try_from(option).ok() != Some(position)
        || options.iter().filter(|o| o["index"] == option).count() != 1
        || decline["dispatchable"] != true
        || decline["disabled"] != false
        || decline["needs_navigation"] != false
        || decline["needs_popup"] != false
        || decline["simple"] != true
        || decline["response_id"].as_u64().is_none()
        || decline["response_value"].as_u64().is_none()
    {
        return Err(uncertain_interview());
    }
    Ok((option, decline.clone()))
}

/// The `game_job_interview` tool (#129): reject or attend a club job interview invitation from
/// the inbox (`index`) and drive the open interview screen (`BoardMeetingDynamicCard`,
/// `TeamSpeakToDynamicCard`, or any `*Interview*DynamicCard` / `*MeetingDynamicCard`) round by
/// round, reporting interview questions/promises/budgets (`prompts`) and response groups.
pub fn job_interview(arguments: &Value) -> ToolResult {
    if crate::write_guard::interview_listing(arguments)? {
        let mut out = meeting(arguments)?;
        out["interview"] = json!(true);
        return Ok(out);
    }
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| "attend".to_string());
    if !matches!(action.as_str(), "attend" | "reject" | "decline") {
        return Err(ToolError::invalid(
            format!("game_job_interview: action must be \"attend\" or \"reject\", not {action:?}"),
            "Pass action as \"attend\" (default) or \"reject\".",
        ));
    }
    let inbox_index = arguments.get("index").and_then(Value::as_i64);

    if matches!(action.as_str(), "reject" | "decline") {
        let idx = inbox_index.filter(|i| *i >= 0).ok_or_else(|| {
            ToolError::invalid(
                "game_job_interview: action \"reject\" requires the inbox message index",
                "Pass index from game_inbox_list or game_advance's blocker.",
            )
        })?;
        // Bracket two option reads with a stable pending message. The bridge
        // dispatch is index-based, so never guess a fallback or retry it.
        let invitation = pending_interview(idx)?;
        let (opt_idx, reject_opt) = interview_decline(idx)?;
        let (current_idx, current) = interview_decline(idx)?;
        if current_idx != opt_idx || current != reject_opt || pending_interview(idx)? != invitation
        {
            return Err(uncertain_interview());
        }
        let res = bridge::inbox_respond(idx, opt_idx, true, true)?;
        return Ok(json!({
            "action": "reject",
            "index": idx,
            "label": reject_opt["label"],
            "response": res,
        }));
    }

    // Attend: if no meeting/interview panel is open yet and an inbox index was given, open
    // "Ir a Entrevista" / "Attend Interview" first.
    if active_meeting_panel()?.is_none()
        && let Some(idx) = inbox_index
    {
        let opts_reply = bridge::inbox_options(idx, true)?;
        let opts = opts_reply["options"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let attend_label = opts
            .iter()
            .find_map(|o| {
                let lbl = o["label"].as_str()?;
                let low = lbl.to_lowercase();
                (low.contains("ir a entrevista")
                    || low.contains("attend interview")
                    || (low.contains("entrevista") && !low.contains("rejeit"))
                    || (low.contains("interview")
                        && !low.contains("declin")
                        && !low.contains("reject")))
                .then(|| lbl.to_string())
            })
            .ok_or_else(|| {
                ToolError::new(
                    Code::NotFound,
                    Backend::GameBridge,
                    format!("inbox message {idx} has no attend-interview action"),
                    "Call game_inbox_options to inspect the message's available actions.",
                )
            })?;
        inbox_open_action(&json!({
            "index": idx,
            "action": attend_label,
            "dialog_accept": true,
        }))?;
        pause();
    }

    let mut out = meeting(arguments)?;
    if let Some(obj) = out.as_object_mut() {
        obj.insert("interview".into(), json!(true));
        if let Some(idx) = inbox_index {
            obj.insert("inbox_index".into(), json!(idx));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Tactic wizard
// ---------------------------------------------------------------------------------------------

/// How a wizard page's option is chosen.
#[derive(Clone, Debug, PartialEq)]
enum Pick {
    First,
    Random,
    Label(String),
}

impl Pick {
    fn of(label: Option<&str>, random: bool) -> Self {
        match label {
            Some(label) => Pick::Label(label.to_string()),
            None if random => Pick::Random,
            None => Pick::First,
        }
    }
}

/// The position a pick takes among `options`, or `None` for a label the page does not offer.
fn pick_index(pick: &Pick, options: &[String], rng: &mut Rng) -> Option<usize> {
    if options.is_empty() {
        return None;
    }
    match pick {
        Pick::First => Some(0),
        Pick::Random => Some(rng.below(options.len())),
        Pick::Label(label) => position(options, label),
    }
}

/// Add labels not yet seen, keeping the order they first showed in.
fn merge_seen(seen: &mut Vec<String>, labels: Vec<String>) {
    for label in labels {
        if !seen.contains(&label) {
            seen.push(label);
        }
    }
}

/// The radio rows under `anchor` that are bound now, with their labels (the `title` text of the
/// row when it has one).
fn option_rows(anchor: &str) -> Result<(Vec<Element>, Vec<String>), ToolError> {
    let radios = shown_under(anchor, "SIRadioButton")?;
    let named = labels_named_except(&radios, Some(RADIO_TITLE), &[SUGGESTED_BADGE])?;
    let labels = if named.iter().any(Option::is_some) {
        named
    } else {
        labels(&radios)?
    };
    Ok(radios
        .into_iter()
        .zip(labels)
        .filter_map(|(radio, label)| label.map(|label| (radio, label)))
        .unzip())
}

/// Visit each page of a virtualised option list from the top, scrolling by [`SCROLL_STEP`],
/// until `visit` returns a value or the list ends.
fn walk<T>(
    anchor: &str,
    scroll: Option<&str>,
    mut visit: impl FnMut(Vec<Element>, Vec<String>) -> Option<T>,
) -> Result<Option<T>, ToolError> {
    let max = match scroll {
        Some(scroll) => {
            let top = bridge::ui_set_value(scroll, json!(0))?;
            pause();
            top["max"].as_f64().unwrap_or(0.0).max(0.0)
        }
        None => 0.0,
    };
    let mut offset = 0.0;
    loop {
        let (rows, labels) = option_rows(anchor)?;
        if let Some(found) = visit(rows, labels) {
            return Ok(Some(found));
        }
        let Some(scroll) = scroll else {
            return Ok(None);
        };
        if offset >= max {
            return Ok(None);
        }
        offset = (offset + SCROLL_STEP).min(max);
        bridge::ui_set_value(scroll, json!(offset))?;
        pause();
    }
}

/// Choose one option of the page under `anchor`: read every option (scrolling), pick, scroll to
/// it and press it. Returns the label chosen and every option the page offers.
fn choose_option(
    step: &str,
    anchor: &str,
    pick: &Pick,
    rng: &mut Rng,
) -> Result<(String, Vec<String>), ToolError> {
    let first = shown_under(anchor, "SIRadioButton")?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, format!("{step}: the options are not on screen")))?;
    let scroll = scroll_of(&first)?;
    let mut options: Vec<String> = Vec::new();
    walk::<()>(anchor, scroll.as_deref(), |_, labels| {
        merge_seen(&mut options, labels);
        None
    })?;
    if options.is_empty() {
        return Err(not_confirmed(step, format!("{step}: no labelled options")));
    }
    let index = pick_index(pick, &options, rng).ok_or_else(|| {
        let want = match pick {
            Pick::Label(label) => label.as_str(),
            _ => "",
        };
        invalid_choice(step, want, &options)
    })?;
    let label = options[index].clone();
    let radio = walk(anchor, scroll.as_deref(), |rows, labels| {
        position(&labels, &label).map(|found| rows[found].clone())
    })?
    .ok_or_else(|| {
        not_confirmed(
            step,
            format!("{step}: {label:?} could not be brought back on screen"),
        )
    })?;
    press(&radio)?;
    pause();
    Ok((label, options))
}

fn wait_for_options(step: &str, anchor: &str) -> Result<(), ToolError> {
    wait_for(step, "its options appearing", || {
        Ok((!shown_under(anchor, "SIRadioButton")?.is_empty()).then_some(()))
    })
}

/// The wizard's shown buttons, in one query scoped to it: an unscoped one stops at the bridge's
/// match limit, which the tactics screen behind the wizard can fill before the wizard's footer.
fn wizard_buttons() -> Result<Vec<Element>, ToolError> {
    let Some(wizard) = first_named(TACTIC_WIZARD)? else {
        return Ok(Vec::new());
    };
    shown(json!({ "type": "SIButton", "under": wizard.path }))
}

/// Press the enabled button under `anchor` that moves the wizard on.
fn press_next(step: &str, anchor: &str) -> Result<(), ToolError> {
    let button = wizard_buttons()?
        .into_iter()
        .find(|button| button.enabled && button.under(anchor))
        .ok_or_else(|| {
            not_confirmed(
                step,
                format!(
                    "{step}: the page's next button is not enabled; the choice did not register"
                ),
            )
        })?;
    press(&button)?;
    pause();
    Ok(())
}

/// Bring the new tactic wizard up: it may be open, behind the tactics screen's intro card, or
/// the tactics screen may be closed. The intro card ("Sem Tácticas Escolhidas") is closed with
/// its close button; whether that alone leads to the wizard is confirmed by the wizard showing.
fn ensure_tactic_wizard() -> Result<(), ToolError> {
    let wizard_shown = || -> Result<bool, ToolError> { Ok(first_named(TACTIC_WIZARD)?.is_some()) };
    if wizard_shown()? {
        return Ok(());
    }
    if !open_panels()?.iter().any(|panel| panel == TACTIC_TOOL) {
        let button = first_named(CLUB_TACTICS_BUTTON)?.ok_or_else(|| {
            ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "the tactics screen is not open and the club's tactics button is not on screen",
                "Open the tactics screen: game_inbox_open_action for the tactics induction message, or return to the club overview, then retry.",
            )
        })?;
        press(&button)?;
        wait_for_panel("tactics", TACTIC_TOOL)?;
    }
    if let Some(card) = first_named(TACTICS_INTRO)? {
        let close = find(json!({ "name": CLOSE_BUTTON, "under": card.path }))?
            .into_iter()
            .find(|close| close.shown)
            .ok_or_else(|| {
                not_confirmed("tactics", "the tactics intro card has no close button")
            })?;
        press(&close)?;
        pause();
        wait_for("tactics", "the intro card closing", || {
            Ok(first_named(TACTICS_INTRO)?.is_none().then_some(()))
        })?;
    }
    if wait_tries(
        "tactics",
        "the new tactic wizard appearing",
        OPEN_TRIES,
        || Ok(wizard_shown()?.then_some(())),
    )
    .is_ok()
    {
        return Ok(());
    }
    // Live (2026-12-01): once the club has a tactic, the tactics screen opens on it and the
    // wizard comes from the tactic picker's "Add" dropdown instead.
    open_wizard_from_picker()?;
    wait_for("tactics", "the new tactic wizard appearing", || {
        Ok(wizard_shown()?.then_some(()))
    })
}

/// Open the new tactic wizard from the tactic picker: the `SIDropdown` beside the element named
/// `Add` lists its rows in a floating menu, and the first row is "Criar Nova Táctica" (then
/// "Carregar Táctica", "Copiar Táctica"). The row is taken by position, the only anchor that does
/// not depend on the language.
fn open_wizard_from_picker() -> Result<(), ToolError> {
    let adds: Vec<Element> = find(json!({ "name": ADD_TACTIC }))?
        .into_iter()
        .filter(|add| add.under(TACTIC_PICKER))
        .collect();
    let Some(add) = adds.iter().find(|add| add.shown).cloned() else {
        // Live (2026-12-01): with three tactics the picker keeps its Add control but hides it.
        let (message, next) = if adds.is_empty() {
            (
                "the tactics screen shows neither the new tactic wizard nor the tactic picker's Add control",
                "Open the tactics screen (game_open_panel TacticalPlannerTool) and retry.",
            )
        } else {
            (
                "every tactic slot is in use: the tactic picker hides its Add control",
                "The club has three tactics; a new one needs a slot freed in the game first.",
            )
        };
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            message,
            next,
        ));
    };
    let dropdown = shown(json!({ "type": "SIDropdown", "under": parent(&add.path) }))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            not_confirmed("tactics", "the tactic picker's Add control has no dropdown")
        })?;
    press(&dropdown)?;
    let first_row = wait_for("tactics", "the tactic picker's menu opening", || {
        Ok(shown(json!({ "type": DROPDOWN_ROW }))?
            .into_iter()
            .find(|row| row.under(FLOATING_MENU)))
    })?;
    press(&first_row)?;
    pause();
    Ok(())
}

/// The wizard's pages in order: the step name, the anchor of its options and the anchor of its
/// next (or confirm) button.
const WIZARD_PAGES: [(&str, &str, &str); 3] = [
    ("style", STYLE_OPTIONS, STYLE_NEXT),
    ("in_possession", IN_POSSESSION_OPTIONS, IN_POSSESSION_NEXT),
    (
        "out_of_possession",
        OUT_OF_POSSESSION_OPTIONS,
        TACTIC_CONFIRM,
    ),
];

/// The "Todos" tab of a formation page, which lists every formation; the page opens on
/// "Sugerido", which lists only the formations the staff suggest.
const ALL_FORMATIONS_TAB: [&str; 2] = ["todos", "all"];

/// The wizard page on screen (an index into [`WIZARD_PAGES`]): the one whose options are shown.
fn wizard_page() -> Result<Option<usize>, ToolError> {
    let radios = shown(json!({ "type": "SIRadioButton" }))?;
    Ok(WIZARD_PAGES
        .iter()
        .position(|(_, options, _)| radios.iter().any(|radio| radio.under(options))))
}

/// Whether a name reads "back" (or "prev"/"previous") as a word of its own: `Back`,
/// `back-button`, `BackButton`, `btn_prev`; not `Background`, `feedback`, `fallback` or
/// `playback`.
fn says_back(name: &str) -> bool {
    // Split on separators and on lower-to-upper case changes, so camel case names split too.
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut previous_lower = false;
    for ch in name.chars() {
        if !ch.is_alphanumeric() {
            words.push(std::mem::take(&mut word));
            previous_lower = false;
            continue;
        }
        if ch.is_uppercase() && previous_lower {
            words.push(std::mem::take(&mut word));
        }
        previous_lower = ch.is_lowercase();
        word.extend(ch.to_lowercase());
    }
    words.push(word);
    words
        .iter()
        .any(|word| matches!(word.as_str(), "back" | "prev" | "previous"))
}

/// The wizard's back button ("<", beside the next or confirm button) on page `page`: an enabled
/// button inside the wizard that is neither a page's next button nor in its option list. One
/// whose name, or the name of an ancestor inside the wizard, reads "back" wins; otherwise the
/// one nearest the page's next button in the tree. The pick is confirmed by the previous page
/// showing, never trusted.
fn wizard_back_button(page: usize) -> Result<Option<Element>, ToolError> {
    let (next, buttons): (Vec<Element>, Vec<Element>) = wizard_buttons()?
        .into_iter()
        .partition(|button| button.under(WIZARD_PAGES[page].2));
    let next = next.into_iter().next();
    let buttons: Vec<Element> = buttons
        .into_iter()
        .filter(|button| {
            button.enabled
                && !WIZARD_PAGES
                    .iter()
                    .any(|(_, options, next)| button.under(options) || button.under(next))
        })
        .collect();
    // Ancestors above the wizard are the screen's, not the wizard's.
    let ancestor_says_back = |button: &Element| {
        button
            .ancestors
            .iter()
            .take_while(|name| name.as_str() != TACTIC_WIZARD)
            .any(|name| says_back(name))
    };
    if let Some(back) = buttons
        .iter()
        .find(|button| button.name.as_deref().is_some_and(says_back) || ancestor_says_back(button))
    {
        return Ok(Some(back.clone()));
    }
    let Some(next) = next else {
        return Ok(None);
    };
    Ok(buttons
        .into_iter()
        .max_by_key(|button| shared_segments(&button.path, &next.path)))
}

/// Walk the wizard back to its first page (the style) with its back button, one page at a time,
/// each confirmed by the previous page's options showing.
fn rewind_tactic_wizard() -> Result<(), ToolError> {
    let mut page = wait_for("style", "its options appearing", wizard_page)?;
    while page > 0 {
        let step = WIZARD_PAGES[page].0;
        let back = wizard_back_button(page)?.ok_or_else(|| {
            not_confirmed(
                step,
                format!(
                    "{step}: the new tactic wizard is on page {} of 3 and shows no back button",
                    page + 1
                ),
            )
        })?;
        press(&back)?;
        pause();
        let previous = page - 1;
        wait_for(step, "the wizard going back a page", || {
            Ok((wizard_page()? == Some(previous)).then_some(()))
        })?;
        page = previous;
    }
    Ok(())
}

/// A formation page refused the label it was given: walk the wizard back to its first page so
/// the next call starts there too, and say whether that worked.
fn unwind_refused(error: ToolError) -> ToolError {
    if error.code != Code::InvalidArgument {
        return error;
    }
    let rewound = rewind_tactic_wizard().is_ok();
    with_extra(error, vec![("wizard_rewound", json!(rewound))])
}

/// The formation pages' "Todos" tab, when it shows.
fn all_formations_tab() -> Result<Option<Element>, ToolError> {
    let Some(wizard) = first_named(TACTIC_WIZARD)? else {
        return Ok(None);
    };
    Ok(shown(json!({ "type": "SIText", "under": wizard.path }))?
        .into_iter()
        .find(|text| plain(text).is_some_and(|label| labelled_as(&label, &ALL_FORMATIONS_TAB))))
}

/// [`choose_option`] on a formation page. A label missing from the suggested formations is
/// looked for again under the "Todos" tab, which lists every formation.
fn choose_formation(
    step: &str,
    anchor: &str,
    pick: &Pick,
    rng: &mut Rng,
) -> Result<(String, Vec<String>), ToolError> {
    let refused = match choose_option(step, anchor, pick, rng) {
        Err(error) if error.code == Code::InvalidArgument && matches!(pick, Pick::Label(_)) => {
            error
        }
        other => return other,
    };
    let Some(tab) = all_formations_tab()? else {
        return Err(refused);
    };
    let (_, before) = option_rows(anchor)?;
    press(&tab)?;
    let _ = poll_for(OPTION_TRIES, || {
        let (_, now) = option_rows(anchor)?;
        Ok((!now.is_empty() && now != before).then_some(()))
    })?;
    wait_for_options(step, anchor)?;
    choose_option(step, anchor, pick, rng)
}

/// The `game_tactic_create` tool: create a tactic through the wizard in three choices (style,
/// in-possession formation, out-of-possession formation), each the label the game shows. A
/// choice left out is the first option, or a random one with `random`.
pub fn tactic_create(arguments: &Value) -> ToolResult {
    let random = arguments["random"].as_bool().unwrap_or(false);
    let (mut rng, seed) = match arguments.get("seed").and_then(Value::as_u64) {
        Some(seed) => (Rng::new(seed), seed),
        None => Rng::from_clock(),
    };
    let style = Pick::of(text_arg(arguments, "style"), random);
    let in_possession = Pick::of(text_arg(arguments, "in_possession"), random);
    let out_of_possession = Pick::of(text_arg(arguments, "out_of_possession"), random);

    ensure_tactic_wizard()?;
    // The game keeps the wizard on the page it was left on, even across screens: a call refused
    // on a formation page used to leave every later call waiting for the style page (#171).
    rewind_tactic_wizard()?;
    let (style, style_options) = choose_option("style", STYLE_OPTIONS, &style, &mut rng)?;
    press_next("style", STYLE_NEXT)?;
    wait_for_options("in_possession", IN_POSSESSION_OPTIONS)?;
    let (in_possession, in_possession_options) = choose_formation(
        "in_possession",
        IN_POSSESSION_OPTIONS,
        &in_possession,
        &mut rng,
    )
    .map_err(unwind_refused)?;
    press_next("in_possession", IN_POSSESSION_NEXT)?;
    wait_for_options("out_of_possession", OUT_OF_POSSESSION_OPTIONS)?;
    let (out_of_possession, out_of_possession_options) = choose_formation(
        "out_of_possession",
        OUT_OF_POSSESSION_OPTIONS,
        &out_of_possession,
        &mut rng,
    )
    .map_err(unwind_refused)?;
    press_next("out_of_possession", TACTIC_CONFIRM)?;
    wait_for("confirm", "the new tactic wizard closing", || {
        Ok(first_named(TACTIC_WIZARD)?.is_none().then_some(()))
    })?;
    dismiss_tutorials()?;
    Ok(json!({
        "created": true,
        "style": style,
        "in_possession": in_possession,
        "out_of_possession": out_of_possession,
        "options": {
            "style": style_options,
            "in_possession": in_possession_options,
            "out_of_possession": out_of_possession_options,
        },
        "random": random,
        "seed": seed,
        "open_panels": open_panels()?,
        "next_step": "Call game_state; if the inbox still holds the game back, call game_advance.",
    }))
}

// ---------------------------------------------------------------------------------------------
// Set-piece wizard
// ---------------------------------------------------------------------------------------------

/// The `N` and `M` of a step counter ("Etapa 2 de 6"), whatever the language around them: exactly
/// two numbers, `1 <= N <= M`, in a short text that has a word or a slash (so a score or a
/// formation such as "4-4" is not one).
fn parse_step(text: &str) -> Option<(u32, u32)> {
    if text.chars().count() > 40 || !text.chars().any(|c| c.is_alphabetic() || c == '/') {
        return None;
    }
    let numbers: Vec<u32> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();
    match numbers.as_slice() {
        [done, total] if *done >= 1 && done <= total => Some((*done, *total)),
        _ => None,
    }
}

/// The staff-suggestion badge: a text under `StaffPreference` (both Portuguese "Sug. da Eq.
/// Técnica" and English "Staff Preference" sit under this container, live 2026-12-04).
fn is_suggestion(text: &Element) -> bool {
    text.under(STAFF_PREFERENCE)
}

#[derive(Clone, Debug, PartialEq)]
struct SetPieceOption {
    element: Element,
    label: String,
    suggested: bool,
}

/// The step counter and the options of the wizard page, from the wizard's texts and the radios
/// shown in it. An option's label is its first text that is not the staff-suggestion badge; it
/// is suggested when the badge is one of its texts, found by its place in any language.
fn read_page(texts: &[Element], radios: &[Element]) -> (Option<(u32, u32)>, Vec<SetPieceOption>) {
    let counter = texts
        .iter()
        .filter(|text| text.shown)
        .find_map(|text| text.text.as_deref().and_then(parse_step));
    let options = radios
        .iter()
        .enumerate()
        .map(|(position, radio)| {
            let inside: Vec<&Element> = texts
                .iter()
                .filter(|text| radio.contains(text))
                .filter(|text| text.text.as_deref().is_some_and(|t| !t.trim().is_empty()))
                .collect();
            SetPieceOption {
                element: radio.clone(),
                label: inside
                    .iter()
                    .find(|text| !is_suggestion(text))
                    .and_then(|text| text.text.clone())
                    .unwrap_or_else(|| format!("option {}", position + 1)),
                suggested: inside.iter().any(|text| is_suggestion(text)),
            }
        })
        .collect();
    (counter, options)
}

/// The staff-suggested option, or the first when none is marked.
fn choose_suggested(options: &[SetPieceOption]) -> Option<usize> {
    options
        .iter()
        .position(|option| option.suggested)
        .or_else(|| (!options.is_empty()).then_some(0))
}

struct SetPiecePage {
    wizard: Element,
    texts: Vec<Element>,
    counter: Option<(u32, u32)>,
    options: Vec<SetPieceOption>,
}

fn read_set_piece_page() -> Result<SetPiecePage, ToolError> {
    let wizard = first_named(SET_PIECE_WIZARD)?.ok_or_else(|| {
        not_confirmed("set_pieces", "the set-piece wizard is not on screen")
            .next("Call game_open_panel with OnThePitchSetPiecesTool and retry; if the tool opens on the editor the wizard was finished already.")
    })?;
    let texts = shown(json!({ "type": "SIText", "under": wizard.path }))?;
    let radios = shown(json!({ "type": "SIRadioButton", "under": wizard.path }))?;
    let (counter, options) = read_page(&texts, &radios);
    Ok(SetPiecePage {
        wizard,
        texts,
        counter,
        options,
    })
}

fn find_label<'a>(texts: &'a [Element], labels: &[&str]) -> Option<&'a Element> {
    texts.iter().find(|text| {
        text.shown
            && text.enabled
            && text
                .text
                .as_deref()
                .is_some_and(|text| labelled_as(text, labels))
    })
}

/// The `game_set_pieces_setup` tool: take the staff's suggested set-piece setup through the
/// wizard, six steps, and confirm. Nothing is pressed in the editor that follows. While a staff
/// member is responsible for set pieces it first takes control, only with `confirm`: once taken,
/// the screen showed no way to hand them back, and the wizard stays open until finished (live
/// 2026-12-04).
pub fn set_pieces_setup(arguments: &Value) -> ToolResult {
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let root = open_set_pieces_tool()?;
    let staff = match wait_set_pieces_screen(&root)? {
        SetPiecesScreen::Wizard if !confirm => {
            return Ok(json!({
                "applied": false,
                "dry_run": true,
                "changed": false,
                "wizard_open": true,
                "next_step": "The set-piece wizard is open; call game_set_pieces_setup with apply: true to walk it with the staff's suggestions.",
            }));
        }
        SetPiecesScreen::Wizard => None,
        SetPiecesScreen::Editor(state) => {
            return Ok(json!({
                "changed": false,
                "confirmed": false,
                "state": state,
                "next_step": "Set pieces are under your control and the wizard is finished; nothing was pressed. game_set_pieces_manage, game_set_piece_routine and game_set_piece_takers_manage edit them.",
            }));
        }
        SetPiecesScreen::Delegated {
            staff,
            take_control,
        } => {
            let enabled = take_control.as_ref().is_some_and(|button| button.enabled);
            if !confirm {
                return Ok(json!({
                    "changed": false,
                    "delegated_to": staff,
                    "take_control_enabled": enabled,
                    "next_step": format!(
                        "Pass apply: true to take control of set pieces from {}: it presses Take Control and walks the six-step wizard with the staff's suggestions. Once in control the screen showed no way to hand set pieces back, and the wizard's choices are known only as it runs.",
                        staff.as_deref().unwrap_or("the staff member")
                    ),
                }));
            }
            let button = take_control.filter(|button| button.enabled).ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "the screen shows no enabled Take Control button",
                    "Nothing was pressed; the club may not let the manager take control of set pieces.",
                )
                .with_details(json!({ "responsible": staff }))
            })?;
            press(&button)?;
            wait_for(
                "set_pieces",
                "the set-piece wizard appearing after Take Control",
                || Ok(first_named(SET_PIECE_WIZARD)?.map(|_| ())),
            )?;
            Some(staff.unwrap_or_else(|| "the staff member".to_string()))
        }
    };
    let mut reply = walk_set_piece_wizard().map_err(|error| match &staff {
        Some(name) => error.next(format!(
            "Control of set pieces was taken from {name}, and the wizard stays open until it is finished. Run game_set_pieces_setup again: it resumes the wizard."
        )),
        None => error,
    })?;
    // Read back: the editor shows a set piece type, and no staff member is named.
    let state = match wait_set_pieces_screen(&open_set_pieces_tool()?)? {
        SetPiecesScreen::Editor(state) => state,
        _ => {
            return Err(not_confirmed(
                "set_pieces",
                "confirmed the set-piece wizard, but the screen does not show the editor",
            ));
        }
    };
    reply["took_control_from"] = json!(staff);
    reply["state"] = state;
    Ok(reply)
}

/// The start button of the set-piece wizard's opening page: its named button first (ADR 0012
/// item 2), then the label fallback, then any enabled `SIButton` under the wizard.
fn find_wizard_start(page: &SetPiecePage) -> Result<Element, ToolError> {
    if let Some(text) = page
        .texts
        .iter()
        .find(|text| text.shown && text.enabled && text.under(SET_PIECE_START_BUTTON))
    {
        return Ok(text.clone());
    }
    if let Some(button) = shown(json!({
        "type": "SIButton",
        "name": SET_PIECE_START_BUTTON,
        "under": page.wizard.path,
    }))?
    .into_iter()
    .find(|button| button.enabled)
    {
        return Ok(button);
    }
    if let Some(text) = find_label(&page.texts, &SET_PIECE_START) {
        return Ok(text.clone());
    }
    shown(json!({ "type": "SIButton", "under": page.wizard.path }))?
        .into_iter()
        .find(|button| button.enabled)
        .ok_or_else(|| {
            not_confirmed(
                "set_pieces",
                "the wizard's start page shows no start button",
            )
        })
}

/// The Next / Confirm button of a set-piece wizard step: its named button (`buttons-next-primary-
/// default`, ADR 0012 item 2) first, falling back to `labels` via the string table.
fn find_wizard_advance(
    page: &SetPiecePage,
    labels: &[&str],
    step: u32,
    total: u32,
    what: &str,
) -> Result<Element, ToolError> {
    if let Some(text) = page
        .texts
        .iter()
        .find(|text| text.shown && text.enabled && text.under(SET_PIECE_NEXT_BUTTON))
    {
        return Ok(text.clone());
    }
    if let Some(button) = shown(json!({
        "type": "SIButton",
        "name": SET_PIECE_NEXT_BUTTON,
        "under": page.wizard.path,
    }))?
    .into_iter()
    .find(|button| button.enabled)
    {
        return Ok(button);
    }
    if let Some(text) = find_label(&page.texts, labels) {
        return Ok(text.clone());
    }
    Err(not_confirmed(
        "set_pieces",
        format!("step {step} of {total} shows no {what} button"),
    ))
}

/// Walk the set-piece wizard from where it stands: the start page, then each step with the
/// staff's suggestion, then confirm.
fn walk_set_piece_wizard() -> ToolResult {
    let mut steps: Vec<Value> = Vec::new();
    let mut page = read_set_piece_page()?;
    if page.counter.is_none() {
        let start = find_wizard_start(&page)?;
        press(&start)?;
        pause();
        wait_for("set_pieces", "the first step appearing", || {
            let page = read_set_piece_page()?;
            Ok(page.counter.map(|_| ()))
        })?;
        page = read_set_piece_page()?;
    }

    for _ in 0..SET_PIECE_PASSES {
        let Some((step, total)) = page.counter else {
            break;
        };
        let chosen = choose_suggested(&page.options).ok_or_else(|| {
            not_confirmed(
                "set_pieces",
                format!("step {step} of {total} shows no options"),
            )
        })?;
        let option = &page.options[chosen];
        press(&option.element)?;
        pause();
        steps.push(json!({
            "step": step,
            "of": total,
            "options": page.options.iter().map(|option| json!({
                "label": option.label,
                "suggested": option.suggested,
            })).collect::<Vec<_>>(),
            "chosen": option.label,
            "staff_suggestion": option.suggested,
        }));
        let last = step >= total;
        let (labels, what) = if last {
            (&SET_PIECE_CONFIRM[..], "confirm")
        } else {
            (&SET_PIECE_NEXT[..], "next")
        };
        // The page's texts as they are after the choice: the button may appear only now.
        let after = read_set_piece_page()?;
        let button = find_wizard_advance(&after, labels, step, total, what)?;
        press(&button)?;
        pause();
        if last {
            wait_for(
                "set_pieces",
                "the wizard closing after the confirmation",
                || {
                    if first_named(SET_PIECE_WIZARD)?.is_none() {
                        return Ok(Some(()));
                    }
                    Ok(read_set_piece_page()?.counter.is_none().then_some(()))
                },
            )?;
            return Ok(json!({
                "confirmed": true,
                "steps": steps,
                "open_panels": open_panels()?,
                "next_step": "The set-piece editor is open and nothing was pressed in it; call game_state, or game_advance to carry on.",
            }));
        }
        let mut next = None;
        wait_for(
            "set_pieces",
            &format!(
                "step {} of {total} appearing; the choice may not have registered",
                step + 1
            ),
            || {
                let now = read_set_piece_page()?;
                if now.counter == Some((step + 1, total)) {
                    next = Some(now);
                    return Ok(Some(()));
                }
                Ok(None)
            },
        )?;
        page = next.ok_or_else(|| not_confirmed("set_pieces", "the next step did not load"))?;
    }
    Err(not_confirmed(
        "set_pieces",
        "the wizard did not reach its last step",
    ))
}

#[cfg(test)]
mod tests;
