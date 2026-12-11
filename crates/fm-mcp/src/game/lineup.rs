//! Team selection, composed in Rust over the bridge primitives (ADR 0011).
//!
//! The plugin only dispatches (`send_event`) and reads (`squad_read`); every decision about the
//! game's records lives here: which event, which action, which FourCC key carries what, how a
//! person identity yields a `PlayerIndex`, and when a write counts as done. A write is done only
//! when a read shows it: the dispatch alone is never reported as success.
//!
//! The record's shape is the slot dropdown's, settled by REA and live dumps (`plugin/README.md`,
//! "Writing a slot"): `DynamicReference{ptvl: 2, qvJ6: DynamicReference{plyr, pIdy, TSix}}` sent as
//! `EventFmxTeamSelectionPickPlayer` with the bound team tactic.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::ui::{Element, find, not_confirmed, pause, plain, press, shown, wait_for};
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// A FourCC record key as the game stores it: the four ASCII bytes, big-endian.
pub const fn fourcc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

/// The reference type both team selection events target.
const TEAM_TACTIC: &str = "FM.UI.TeamTacticReference";
/// `EventFmxQuickPick`: the screen's "Escolha Rápida".
const EVENT_QUICK_PICK: u32 = 43;
/// `EventFmxTeamSelectionPickPlayer`: a player chosen in a slot's dropdown.
const EVENT_PICK_PLAYER: u32 = 826_434_931;

/// `EventFmxTeamSelectionClearPlayer`: "Retirar da Posição" in a slot's dropdown.
const EVENT_CLEAR_PLAYER: u32 = 843_400_759;

/// The dropdown option's action; 2 forwards the option to `EVENT_PICK_PLAYER`, 3 to
/// `EVENT_CLEAR_PLAYER`.
const ACTION: u32 = fourcc(b"ptvl");
const ACTION_PICK_PLAYER: i64 = 2;
const ACTION_CLEAR_PLAYER: i64 = 3;
/// The bag that carries the pick's arguments.
const PICK: u32 = fourcc(b"qvJ6");
/// The person, as an `FM.UI.PersonReference`.
const PERSON: u32 = fourcc(b"plyr");
/// The player's `PlayerIndex`: the value the game takes the player from.
const PLAYER_INDEX: u32 = fourcc(b"pIdy");
/// The slot's `TeamSelectionIndex`.
const SELECTION_INDEX: u32 = fourcc(b"TSix");

/// The identity pair whose value is `0x1000000 | PlayerIndex`.
const PERSON_INDEX_PAIR: u32 = fourcc(b"dref");
const PERSON_INDEX_TAG: i64 = 0x0100_0000;

/// Selection indexes 0–10 are the pitch; 11 and up the bench.
const PITCH_SLOTS: i64 = 11;

const OPEN_SELECTION: &str = "Open FullScreenTeamSelection with game_open_panel, then retry.";

/// A person identity as the game reports it (`id:value` pairs joined by commas), with the
/// `PlayerIndex` its `dref` pair carries. Good only for the game session that read it.
#[derive(Debug, PartialEq, Eq)]
pub struct Identity {
    text: String,
    player_index: i64,
}

impl Identity {
    pub fn parse(text: &str) -> Result<Self, ToolError> {
        let invalid = |why: String| {
            ToolError::invalid(
                format!("player {text:?} {why}"),
                "Pass a person identity from game_people (its person field), read in this game session.",
            )
        };
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let mut player_index = None;
        let mut pairs = 0;
        for part in compact.split(',').filter(|part| !part.is_empty()) {
            let (id, value) = part
                .split_once(':')
                .ok_or_else(|| invalid("is not id:value pairs".into()))?;
            let id: u32 = id
                .parse()
                .map_err(|_| invalid(format!("has a pair id {id:?} that is not a u32")))?;
            let value: i64 = value
                .parse::<i32>()
                .map_err(|_| invalid(format!("has a pair value {value:?} that is not an i32")))?
                .into();
            if id == PERSON_INDEX_PAIR && value & !0x00FF_FFFF == PERSON_INDEX_TAG {
                player_index = Some(value & 0x00FF_FFFF);
            }
            pairs += 1;
        }
        if pairs == 0 {
            return Err(invalid("is empty".into()));
        }
        let player_index = player_index.ok_or_else(|| {
            invalid(format!(
                "has no {PERSON_INDEX_PAIR} pair carrying a player index; it is not a player"
            ))
        })?;
        Ok(Self {
            text: compact,
            player_index,
        })
    }
}

/// The value `EVENT_PICK_PLAYER` carries to put `player` into `slot`.
pub fn pick_value(player: &Identity, slot: i64) -> Value {
    let key = |code: u32| code.to_string();
    json!({"record": {
        key(ACTION): {"int": ACTION_PICK_PLAYER},
        key(PICK): {"record": {
            key(PERSON): {"person": player.text},
            key(PLAYER_INDEX): {"int": player.player_index},
            key(SELECTION_INDEX): {"int": slot},
        }},
    }})
}

/// The value `EVENT_CLEAR_PLAYER` carries to empty `slot`. The screen's own clear also carries the
/// option's label under `qvJ6` (its text in the game's language); the game does not need it.
pub fn clear_value(slot: i64) -> Value {
    let key = |code: u32| code.to_string();
    json!({"record": {
        key(ACTION): {"int": ACTION_CLEAR_PLAYER},
        key(SELECTION_INDEX): {"int": slot},
    }})
}

/// Whether every pitch slot of the bound selection holds exactly one person.
pub(crate) fn pitch_filled() -> Result<bool, ToolError> {
    Ok(eleven(&selection()?).is_some())
}

/// The pitch as `squad_read` reports it, shaped like `lineup_read`'s `pitch` result.
///
/// The plugin's pitch source (the `tactic-positions2` bindings branch) is published by the game
/// only from the second time the team selection screen opens after a tactic change (live,
/// 2026-12-02), while `squad_read` lists every slot's holder whenever the screen is open. This is
/// the fallback for the first open. It is `verified` only when every pitch slot has exactly one
/// holder; otherwise `filled` stays null and `note` says so.
pub(crate) fn pitch_from_selection() -> Result<Value, ToolError> {
    let people = selection()?;
    let slots: Vec<Value> = (0..PITCH_SLOTS)
        .map(|slot| {
            let holders: Vec<&Selected> = people
                .iter()
                .filter(|person| person.selection_index == Some(slot))
                .collect();
            let only = (holders.len() == 1).then(|| holders[0]);
            json!({
                "slot": slot.to_string(),
                "selection_index": slot,
                "empty": if holders.is_empty() { Value::Null } else { json!(false) },
                "player": only.map(|person| &person.person),
                "player_index": only.and_then(|person| person.player_index),
                "holders": holders.len(),
            })
        })
        .collect();
    let verified = eleven(&people).is_some();
    let found = !people.is_empty();
    Ok(json!({
        "source": "squad_read",
        "total": found.then_some(PITCH_SLOTS),
        "filled": verified.then_some(PITCH_SLOTS),
        "verified": verified,
        "slots": if found { slots } else { Vec::new() },
        "note": (!verified).then_some(
            "squad_read did not show exactly one person in every pitch slot (selection index 0-10)"
        ),
    }))
}

/// One person the team selection screen has bound.
#[derive(Clone, Debug, PartialEq)]
struct Selected {
    person: String,
    player_index: Option<i64>,
    selection_index: Option<i64>,
}

impl Selected {
    fn to_json(&self) -> Value {
        json!({
            "person": self.person,
            "player_index": self.player_index,
            "selection_index": self.selection_index,
        })
    }
}

/// The people the screens have bound, through `squad_read`.
fn selection() -> Result<Vec<Selected>, ToolError> {
    let reply = bridge::people(None).map_err(refused)?;
    Ok(reply
        .get("people")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some(Selected {
                person: row.get("person")?.as_str()?.to_string(),
                player_index: row.get("player_index").and_then(Value::as_i64),
                selection_index: row.get("selection_index").and_then(Value::as_i64),
            })
        })
        .collect())
}

fn refused(error: ToolError) -> ToolError {
    if error.code == Code::BackendError {
        error.next(OPEN_SELECTION)
    } else {
        error
    }
}

/// The eleven, by selection index, when every pitch slot holds exactly one person.
fn eleven(people: &[Selected]) -> Option<Vec<&Selected>> {
    (0..PITCH_SLOTS)
        .map(|slot| {
            let mut holders = people
                .iter()
                .filter(|person| person.selection_index == Some(slot));
            let first = holders.next()?;
            holders.next().is_none().then_some(first)
        })
        .collect()
}

/// Read the selection until `done` holds, or give up after `READ_BACK_TRIES`.
fn read_back(done: impl Fn(&[Selected]) -> bool) -> Result<(bool, Vec<Selected>), ToolError> {
    crate::game::ui::read_until(
        crate::game::ui::READ_BACK_TRIES,
        selection,
        |slots: &Vec<Selected>| done(slots),
    )
}

fn by_index(people: &[Selected], player_index: i64) -> Option<&Selected> {
    people
        .iter()
        .find(|person| person.player_index == Some(player_index))
}

/// The `game_lineup_set` tool: put `player` into `slot` and confirm it by reading the selection back.
pub fn lineup_set(arguments: &Value) -> ToolResult {
    let player = Identity::parse(
        arguments
            .get("player")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    )?;
    let slot = arguments.get("slot").and_then(Value::as_i64).unwrap_or(-1);

    let before = selection()?;
    if before.is_empty() {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "no screen has bound a team selection: game_people found nobody",
            OPEN_SELECTION,
        ));
    }
    // The game trusts the index it is sent: an index outside the bound selection put a person
    // from outside the squad into the slot (live, 2026-11-30). Only a bound person is picked.
    let Some(bound) = by_index(&before, player.player_index) else {
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!(
                "player index {} is not in the selection the screen has bound ({} people)",
                player.player_index,
                before.len()
            ),
            "Call game_people and pass the person field of one of its rows.",
        ));
    };
    let from = bound.selection_index;
    let occupant = before
        .iter()
        .find(|person| person.selection_index == Some(slot))
        .cloned();
    if from == Some(slot) {
        return Ok(json!({
            "confirmed": true,
            "changed": false,
            "player": player.text,
            "player_index": player.player_index,
            "slot": slot,
            "note": "the player already held this slot; nothing was sent",
        }));
    }

    let dispatch = bridge::send_event(EVENT_PICK_PLAYER, TEAM_TACTIC, pick_value(&player, slot))
        .map_err(refused)?;
    let (confirmed, after) = read_back(|people| {
        by_index(people, player.player_index).and_then(|person| person.selection_index)
            == Some(slot)
    })?;
    let now = by_index(&after, player.player_index).and_then(|person| person.selection_index);
    if !confirmed {
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            format!(
                "the pick was sent but the selection shows player index {} at {} instead of slot {slot}",
                player.player_index,
                now.map_or("no slot".to_string(), |index| format!("slot {index}")),
            ),
            "Call game_people to see the selection; take the player's identity from it (identities change between game sessions) and retry.",
        )
        .with_details(json!({"dispatch": dispatch, "from": from, "now": now})));
    }
    let displaced = occupant.and_then(|occupant| {
        let index = occupant.player_index?;
        let moved_to = by_index(&after, index).and_then(|person| person.selection_index);
        Some(json!({
            "person": occupant.person,
            "player_index": index,
            "from": slot,
            "to": moved_to,
        }))
    });
    Ok(json!({
        "confirmed": true,
        "changed": true,
        "player": player.text,
        "player_index": player.player_index,
        "slot": slot,
        "from": from,
        "displaced": displaced,
    }))
}

/// The `game_lineup_clear` tool: take whoever holds `slot` out of the selection and confirm it by
/// reading the selection back.
pub fn lineup_clear(arguments: &Value) -> ToolResult {
    let slot = arguments
        .get("slot")
        .and_then(Value::as_i64)
        .filter(|slot| *slot >= 0)
        .ok_or_else(|| {
            ToolError::invalid(
                "slot must be a selection index of 0 or more",
                "Pass the slot's selection_index from game_people: 0-10 the pitch, 11 and up the bench.",
            )
        })?;

    let before = selection()?;
    if before.is_empty() {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "no screen has bound a team selection: game_people found nobody",
            OPEN_SELECTION,
        ));
    }
    let Some(occupant) = before
        .iter()
        .find(|person| person.selection_index == Some(slot))
        .cloned()
    else {
        return Ok(json!({
            "confirmed": true,
            "changed": false,
            "slot": slot,
            "cleared": null,
            "note": "the slot was already empty; nothing was sent",
        }));
    };

    let dispatch =
        bridge::send_event(EVENT_CLEAR_PLAYER, TEAM_TACTIC, clear_value(slot)).map_err(refused)?;
    let (confirmed, after) = read_back(|people| {
        !people
            .iter()
            .any(|person| person.selection_index == Some(slot))
    })?;
    if !confirmed {
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            format!("the clear was sent but slot {slot} still holds a person"),
            "Call game_people to see the selection, then retry.",
        )
        .with_details(json!({"dispatch": dispatch, "occupant": occupant.to_json()})));
    }
    let now = occupant
        .player_index
        .and_then(|index| by_index(&after, index))
        .and_then(|person| person.selection_index);
    Ok(json!({
        "confirmed": true,
        "changed": true,
        "slot": slot,
        "cleared": {
            "person": occupant.person,
            "player_index": occupant.player_index,
            "now": now,
        },
    }))
}

const QUICK_PICK_HOST: &str = "SpeakToActionsVisible-QuickPick";
const FLOATING_MENU: &str = "FloatingElement";

/// Quick Pick dropdown mode choice (index 0..6, alias, or PT/EN label).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QuickPickMode {
    Index(usize),
    Label(String),
}

/// Canonical aliases for the 7 fixed slots in `SpeakToActionsVisible-QuickPick` -> `SIDropdown` ->
/// `FloatingElement` (live 2026-12-07 on FM 27):
/// 0: Escolha Rápida / Quick Pick
/// 1: Escolher Sem Restrições / Pick Without Restrictions
/// 2: Escolher Rotação do Plantel / Pick Squad Rotation
/// 3: Escolher Jovens Promessas / Pick Hot Prospects
/// 4: Gerir formação inicial da equipa / Manage Team Starting XI
/// 5: Escolher funções / Pick Roles
/// 6: Limpar / Clear Selection
const QUICK_PICK_ALIASES: [(usize, &[&str]); 7] = [
    (
        0,
        &[
            "quick_pick",
            "quick pick",
            "default",
            "escolha rápida",
            "escolha rapida",
        ],
    ),
    (
        1,
        &[
            "unrestricted",
            "no_restrictions",
            "without_restrictions",
            "sem restrições",
            "sem restricoes",
        ],
    ),
    (
        2,
        &["rotate", "rotation", "squad_rotation", "rotação", "rotacao"],
    ),
    (
        3,
        &[
            "youth",
            "youngsters",
            "prospects",
            "hot_prospects",
            "jovens",
            "jovens promessas",
        ],
    ),
    (
        4,
        &[
            "manage_starting_xi",
            "manage_xi",
            "manage",
            "gerir formação",
            "gerir formacao",
        ],
    ),
    (
        5,
        &[
            "pick_roles",
            "roles",
            "funções",
            "funcoes",
            "escolher funções",
        ],
    ),
    (6, &["clear", "clear_selection", "limpar"]),
];

fn normalize_mode_key(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .replace('-', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Resolve a `QuickPickMode` against the live labels shown in the Quick Pick `FloatingElement` menu.
pub(crate) fn resolve_quick_pick_mode(choice: &QuickPickMode, labels: &[String]) -> Option<usize> {
    match choice {
        QuickPickMode::Index(idx) => (*idx < labels.len()).then_some(*idx),
        QuickPickMode::Label(raw) => {
            let q = normalize_mode_key(raw);
            if q.is_empty() {
                return None;
            }
            let q_space = q.replace('_', " ");
            // 1. Exact case-insensitive match against live labels.
            if let Some(idx) = labels
                .iter()
                .position(|l| normalize_mode_key(l) == q || normalize_mode_key(l) == q_space)
            {
                return Some(idx);
            }
            // 2. Canonical slot index when the 7-entry menu is present (language-independent).
            if labels.len() == QUICK_PICK_ALIASES.len() {
                for (slot, aliases) in QUICK_PICK_ALIASES {
                    if aliases
                        .iter()
                        .any(|a| *a == q || *a == q_space || a.replace('_', " ") == q_space)
                    {
                        return Some(slot);
                    }
                }
            }
            // 3. Alias substring against live labels.
            for (_, aliases) in QUICK_PICK_ALIASES {
                if aliases
                    .iter()
                    .any(|a| *a == q || *a == q_space || a.replace('_', " ") == q_space)
                    && let Some(idx) = labels.iter().position(|l| {
                        let ln = normalize_mode_key(l);
                        aliases.iter().any(|a| ln.contains(&a.replace('_', " ")))
                    })
                {
                    return Some(idx);
                }
            }
            // 4. Direct substring match against live labels.
            labels
                .iter()
                .position(|l| normalize_mode_key(l).contains(&q_space))
        }
    }
}

fn parse_quick_pick_mode(arguments: &Value) -> Result<Option<QuickPickMode>, ToolError> {
    let Some(v) = arguments.get("mode") else {
        return Ok(None);
    };
    if v.is_null() {
        return Ok(None);
    }
    if let Some(idx) = v.as_u64() {
        return Ok(Some(QuickPickMode::Index(idx as usize)));
    }
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        return Ok(Some(QuickPickMode::Label(trimmed.to_string())));
    }
    Err(ToolError::invalid(
        "mode must be a 0-based index or a Quick Pick mode name/alias",
        "Pass mode as 0..6, an alias (quick_pick, unrestricted, rotate, youth, manage_starting_xi, pick_roles, clear), or a menu label.",
    ))
}

fn quick_pick_dropdown(mode: Option<&QuickPickMode>, list_only: bool) -> ToolResult {
    const STEP: &str = "quick_pick_mode";
    if !crate::game::ui::open_panels()?
        .iter()
        .any(|p| p == "FullScreenTeamSelection")
    {
        bridge::open_tab(Some("FullScreenTeamSelection")).map_err(refused)?;
        crate::game::ui::wait_for_panel(STEP, "FullScreenTeamSelection")?;
        pause();
    }
    let host = wait_for(
        STEP,
        "SpeakToActionsVisible-QuickPick on team selection screen",
        || {
            Ok(shown(json!({ "name": QUICK_PICK_HOST, "limit": 3 }))?
                .into_iter()
                .next())
        },
    )?;
    let dropdown = shown(json!({ "type": "SIDropdown", "under": host.path, "limit": 3 }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(STEP, "Quick Pick SIDropdown not found"))?;

    let open_floating = || -> Result<Option<Element>, ToolError> {
        Ok(find(json!({ "name": FLOATING_MENU, "limit": 5 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    };
    let menu = if let Some(existing) = open_floating()? {
        existing
    } else {
        press(&dropdown)?;
        wait_for(STEP, "Quick Pick dropdown menu opening", open_floating)?
    };
    let items: Vec<(String, Element)> = shown(json!({
        "type": "SIText",
        "name": "text",
        "under": menu.path,
        "limit": 30
    }))?
    .into_iter()
    .filter_map(|el| {
        let s = plain(&el)?;
        (!s.is_empty()).then_some((s, el))
    })
    .collect();
    let labels: Vec<String> = items.iter().map(|(l, _)| l.clone()).collect();
    let aliases: Vec<&str> = QUICK_PICK_ALIASES.iter().map(|(_, a)| a[0]).collect();

    if list_only || mode.is_none() {
        let _ = press(&dropdown);
        return Ok(json!({
            "listed": true,
            "options": labels,
            "aliases": aliases,
            "next_step": "Call game_quick_pick with mode (0-based index, alias, or label).",
        }));
    }

    let want = mode.expect("checked is_some above");
    let Some(picked_idx) = resolve_quick_pick_mode(want, &labels) else {
        let _ = press(&dropdown);
        return Err(ToolError::invalid(
            format!("no Quick Pick mode matches {want:?}"),
            "Pass mode as 0..6, an alias (quick_pick, unrestricted, rotate, youth, manage_starting_xi, pick_roles, clear), or one of details.options.",
        )
        .with_details(json!({ "options": labels, "aliases": aliases })));
    };
    let (chosen_label, chosen_el) = items[picked_idx].clone();
    let canonical = QUICK_PICK_ALIASES
        .get(picked_idx)
        .map(|(_, a)| a[0])
        .unwrap_or("custom");
    let before = selection().ok();
    press(&chosen_el)?;
    pause();

    let is_clear = canonical == "clear";
    let is_non_xi = matches!(canonical, "clear" | "pick_roles" | "manage_starting_xi");

    let old: Option<Vec<Selected>> = before
        .as_ref()
        .and_then(|b| eleven(b).map(|old| old.into_iter().cloned().collect()));
    let after = if is_clear {
        read_back(|people| {
            people
                .iter()
                .all(|p| p.selection_index.is_none_or(|idx| idx < 0))
        })?
        .1
    } else if is_non_xi {
        selection().unwrap_or_default()
    } else {
        read_back(|people| match (&old, eleven(people)) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some(old), Some(new)) => new.into_iter().ne(old.iter()),
        })?
        .1
    };

    let mut pitch: Vec<&Selected> = after
        .iter()
        .filter(|p| {
            p.selection_index
                .is_some_and(|i| (0..PITCH_SLOTS).contains(&i))
        })
        .collect();
    pitch.sort_by_key(|p| p.selection_index);
    let mut bench: Vec<&Selected> = after
        .iter()
        .filter(|p| p.selection_index.is_some_and(|i| i >= PITCH_SLOTS))
        .collect();
    bench.sort_by_key(|p| p.selection_index);

    if !is_non_xi && eleven(&after).is_none() {
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            format!(
                "Quick Pick mode {chosen_label:?} was pressed but {} of {PITCH_SLOTS} pitch slots hold one person",
                pitch.len()
            ),
            "Call game_lineup_read to inspect the selection.",
        )
        .with_details(json!({ "mode": canonical, "label": chosen_label, "filled": pitch.len() })));
    }
    let changed = before
        .as_ref()
        .and_then(|b| eleven(b))
        .zip(eleven(&after))
        .map(|(old_xi, new_xi)| old_xi != new_xi)
        .unwrap_or(true);

    Ok(json!({
        "confirmed": true,
        "mode": canonical,
        "label": chosen_label,
        "options": labels,
        "changed": changed,
        "pitch": pitch.iter().map(|p| p.to_json()).collect::<Vec<_>>(),
        "bench": bench.iter().map(|p| p.to_json()).collect::<Vec<_>>(),
    }))
}

/// Only this negotiated result is evidence that the game thread returned *before* dispatch.
fn undispatched_ambiguity(reply: &Value) -> bool {
    reply["dispatched"] == false
        && reply["reason"] == "ambiguous_bound_target"
        && reply["event_id"] == EVENT_QUICK_PICK
        && reply["target"]["type"] == TEAM_TACTIC
        && reply["target"]["candidates"]
            .as_u64()
            .is_some_and(|n| n > 1)
}

/// With two native targets, let the game's visible Quick Pick choose the tactic that owns the
/// selection screen. Do not reuse a pre-existing floating menu, a truncated search or a mode index.
fn visible_default_quick_pick() -> ToolResult {
    const STEP: &str = "quick_pick_target";
    let guard = |message| not_confirmed(STEP, message);
    let search = |q: Value| -> Result<Vec<Element>, ToolError> {
        let reply = bridge::ui_find(q.as_object().unwrap().clone())?;
        let rows = reply["matches"]
            .as_array()
            .filter(|_| reply["complete"] == true)
            .ok_or_else(|| guard("the visible control search was incomplete"))?;
        Ok(rows
            .iter()
            .map(Element::parse)
            .filter(|e| e.shown)
            .collect())
    };
    let only = |els: Vec<Element>| -> Result<Element, ToolError> {
        let [el] = els.as_slice() else {
            return Err(guard("expected exactly one visible Quick Pick control"));
        };
        if !el.enabled || el.path.is_empty() {
            return Err(guard("the visible Quick Pick control is unavailable"));
        }
        Ok(el.clone())
    };
    let on_selection = || -> Result<(), ToolError> {
        if crate::game::ui::panel_open("FullScreenTeamSelection")? {
            Ok(())
        } else {
            Err(guard(
                "FullScreenTeamSelection is not open; nothing was selected",
            ))
        }
    };
    on_selection()?;
    let popups = || search(json!({"name": FLOATING_MENU,"limit":200}));
    if popups()?.iter().any(|e| e.children > 0) {
        return Err(guard("another menu is already open; nothing was selected"));
    }
    let host = only(search(json!({"name": QUICK_PICK_HOST,"limit":200}))?)?;
    let dropdown = only(search(
        json!({"type":"SIDropdown","under":host.path,"limit":200}),
    )?)?;
    if !host.contains(&dropdown) {
        return Err(guard("dropdown is not inside the Quick Pick control"));
    }
    let fields =
        json!({"path":dropdown.path,"expect_type":"SIDropdown","under_named":QUICK_PICK_HOST});
    bridge::request("ui_press", fields.as_object().unwrap().clone())?;
    let menu = wait_for(STEP, "the Quick Pick menu opening", || {
        let els: Vec<_> = popups()?.into_iter().filter(|e| e.children > 0).collect();
        if els.is_empty() {
            Ok(None)
        } else {
            only(els).map(Some)
        }
    })?;
    let rows = search(json!({"type":"SIText","name":"text","under":menu.path,"limit":200}))?;
    // The independently observed PT/EN menu contains both Quick Pick and Clear Selection.
    // The exact label identifies the normal action; the sibling label checks menu identity.
    let labelled = |el: &Element, labels: &[&str]| {
        menu.contains(el) && plain(el).is_some_and(|s| crate::game::labels::is_label(&s, labels))
    };
    if !rows
        .iter()
        .any(|e| labelled(e, &["Limpar", "Clear Selection"]))
    {
        return Err(guard("menu does not contain the expected Quick Pick modes"));
    }
    let item = only(
        rows.iter()
            .filter(|e| labelled(e, &["Escolha Rápida", "Quick Pick"]))
            .cloned()
            .collect(),
    )?;
    on_selection()?;
    let fields = json!({"path":item.path, "exact_text":item.text,"expect_type":"SIText","under_named":FLOATING_MENU});
    bridge::request("ui_press", fields.as_object().unwrap().clone())
}

/// The `game_quick_pick` tool: the game's own quick pick, confirmed when the eleven pitch slots
/// each hold one person. Supports optional `mode` (0..6, alias such as `rotate`, `youth`,
/// `unrestricted`, `pick_roles`, `clear`, or menu label) and `list_only: true` via the
/// `SpeakToActionsVisible-QuickPick` dropdown (#140).
pub fn quick_pick(arguments: &Value) -> ToolResult {
    let list_only = arguments
        .get("list_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mode = parse_quick_pick_mode(arguments)?;
    if list_only || mode.is_some() {
        return quick_pick_dropdown(mode.as_ref(), list_only);
    }
    let before = selection()?;
    let fields = json!({"event_id":EVENT_QUICK_PICK, "target":{"bound":TEAM_TACTIC},
        "value":null, "report_ambiguity":true});
    let native =
        bridge::request("send_event", fields.as_object().unwrap().clone()).map_err(refused)?;
    let via_control = undispatched_ambiguity(&native);
    let dispatch = if via_control {
        visible_default_quick_pick()?
    } else if native["dispatched"] == true {
        native
    } else {
        return Err(not_confirmed(
            "quick_pick",
            "native dispatch status is unknown; inspect the selection before retrying",
        ));
    };
    // With the pitch already full, a full eleven proves nothing until the selection moves: wait
    // for a change, and take an unchanged eleven only once the read-back has run out (the quick
    // pick may well choose the same players).
    let old: Option<Vec<Selected>> = eleven(&before).map(|old| old.into_iter().cloned().collect());
    let (_moved, after) = read_back(|people| match (&old, eleven(people)) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(old), Some(new)) => new.into_iter().ne(old.iter()),
    })?;
    let Some(pitch) = eleven(&after) else {
        let filled = (0..PITCH_SLOTS)
            .filter(|slot| {
                after
                    .iter()
                    .any(|person| person.selection_index == Some(*slot))
            })
            .count();
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            format!("the quick pick was sent but {filled} of the {PITCH_SLOTS} pitch slots hold one person"),
            "Call game_people to see the selection; if it is empty, open FullScreenTeamSelection with game_open_panel and retry.",
        )
        .with_details(json!({"dispatch": dispatch, "filled": filled})));
    };
    if via_control && eleven(&before).is_some_and(|old| old == pitch) {
        return Err(not_confirmed(
            "quick_pick",
            "the Quick Pick control was pressed but the eleven was already full and did not change; inspect the pitch before retrying",
        ));
    }
    let mut bench: Vec<&Selected> = after
        .iter()
        .filter(|person| {
            person
                .selection_index
                .is_some_and(|index| index >= PITCH_SLOTS)
        })
        .collect();
    bench.sort_by_key(|person| person.selection_index);
    Ok(json!({
        "confirmed": true,
        "changed": eleven(&before).map(|old| old != pitch) != Some(false),
        "pitch": pitch.iter().map(|person| person.to_json()).collect::<Vec<_>>(),
        "bench": bench.iter().map(|person| person.to_json()).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    const STRIKER: &str = "825307168:28,1198877028:28268,1685218662:16783888";

    #[test]
    fn the_keys_are_the_fourcc_codes_the_game_dumped() {
        assert_eq!(ACTION, 1_886_680_684);
        assert_eq!(PICK, 1_903_577_654);
        assert_eq!(PERSON, 1_886_157_170);
        assert_eq!(PLAYER_INDEX, 1_883_858_041);
        assert_eq!(SELECTION_INDEX, 1_414_752_632);
        assert_eq!(PERSON_INDEX_PAIR, 1_685_218_662);
    }

    #[test]
    fn an_identity_yields_its_player_index() {
        let identity = Identity::parse(STRIKER).unwrap();
        assert_eq!(identity.player_index, 6_672);
        // The goalkeeper of the live dump: 16783596 is PlayerIndex 6380.
        let keeper = Identity::parse("825307168:28, 1685218662:16783596").unwrap();
        assert_eq!(keeper.player_index, 6_380);
        assert_eq!(keeper.text, "825307168:28,1685218662:16783596");
    }

    #[test]
    fn an_identity_without_a_player_index_is_refused() {
        for bad in [
            "",
            "garbage",
            "825307168:28",
            "1685218662:5",
            "x:1",
            "1:99999999999",
        ] {
            let error = Identity::parse(bad).unwrap_err();
            assert_eq!(error.code, Code::InvalidArgument, "{bad}");
            assert!(error.next_step.contains("game_people"), "{bad}");
        }
    }

    #[test]
    fn the_pick_value_is_the_dropdowns_record() {
        let value = pick_value(&Identity::parse(STRIKER).unwrap(), 9);
        assert_eq!(
            value,
            json!({"record": {
                "1886680684": {"int": 2},
                "1903577654": {"record": {
                    "1886157170": {"person": STRIKER},
                    "1883858041": {"int": 6672},
                    "1414752632": {"int": 9},
                }},
            }})
        );
    }

    fn person(player_index: i64, selection_index: i64) -> Value {
        json!({
            "person": format!("825307168:28,1685218662:{}", PERSON_INDEX_TAG | player_index),
            "player_index": player_index,
            "selection_index": selection_index,
        })
    }

    /// A bridge whose selection is `before` until a `send_event` arrives and `after` from then on.
    fn bridge(before: Vec<Value>, after: Vec<Value>) -> ScriptedServer {
        let mut sent = false;
        ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "send_event" => {
                    sent = true;
                    json!({"dispatched": true})
                }
                "squad_read" => json!({"people": if sent { &after } else { &before }}),
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        })
    }

    fn eleven_from(first_player: i64) -> Vec<Value> {
        (0..PITCH_SLOTS)
            .map(|slot| person(first_player + slot, slot))
            .collect()
    }

    #[test]
    fn lineup_set_sends_the_pick_and_confirms_the_swap() {
        let mut before = eleven_from(100);
        before.push(person(200, 11));
        let mut after = eleven_from(100);
        after[9] = person(200, 9);
        after.push(person(109, 11));
        let server = bridge(before, after);
        let _env = BridgeEnv::set(server.addr());
        let player = format!("825307168:28,1685218662:{}", PERSON_INDEX_TAG | 200);

        let reply = lineup_set(&json!({"player": player, "slot": 9})).unwrap();
        assert_eq!(reply["confirmed"], json!(true));
        assert_eq!(reply["from"], json!(11));
        assert_eq!(reply["displaced"]["player_index"], json!(109));
        assert_eq!(reply["displaced"]["to"], json!(11));

        let requests = server.requests();
        let sent: Vec<_> = requests
            .iter()
            .filter(|request| request["op"] == json!("send_event"))
            .collect();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["event_id"], json!(EVENT_PICK_PLAYER));
        assert_eq!(sent[0]["target"], json!({"bound": TEAM_TACTIC}));
        assert_eq!(
            sent[0]["value"]["record"]["1903577654"]["record"]["1883858041"],
            json!({"int": 200})
        );
        assert_eq!(
            requests[0]["op"],
            json!("squad_read"),
            "the selection is read before the write"
        );
    }

    #[test]
    fn lineup_set_that_does_not_show_is_not_confirmed() {
        let mut before = eleven_from(100);
        before.push(person(200, 11));
        let server = bridge(before.clone(), before);
        let _env = BridgeEnv::set(server.addr());
        let player = format!("825307168:28,1685218662:{}", PERSON_INDEX_TAG | 200);

        let error = lineup_set(&json!({"player": player, "slot": 9})).unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert!(error.message.contains("slot 11"), "{}", error.message);
        assert!(!error.retryable);
    }

    #[test]
    fn lineup_set_with_no_selection_bound_sends_nothing() {
        let server = bridge(vec![], vec![]);
        let _env = BridgeEnv::set(server.addr());
        let error = lineup_set(&json!({"player": STRIKER, "slot": 1})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
        assert!(error.next_step.contains("FullScreenTeamSelection"));
        assert!(
            server
                .requests()
                .iter()
                .all(|request| request["op"] != json!("send_event"))
        );
    }

    #[test]
    fn lineup_set_refuses_a_player_outside_the_bound_selection() {
        let server = bridge(eleven_from(100), eleven_from(100));
        let _env = BridgeEnv::set(server.addr());
        let error = lineup_set(&json!({"player": STRIKER, "slot": 1})).unwrap_err();
        assert_eq!(error.code, Code::NotFound);
        assert!(error.message.contains("6672"), "{}", error.message);
        assert!(
            server
                .requests()
                .iter()
                .all(|request| request["op"] != json!("send_event"))
        );
    }

    #[test]
    fn lineup_set_refuses_a_bad_identity_before_the_bridge() {
        let error = lineup_set(&json!({"player": "825307168:28", "slot": 1})).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
    }

    #[test]
    fn the_clear_value_is_the_dropdowns_record_without_its_label() {
        assert_eq!(
            clear_value(15),
            json!({"record": {
                "1886680684": {"int": 3},
                "1414752632": {"int": 15},
            }})
        );
    }

    #[test]
    fn lineup_clear_sends_the_clear_and_confirms_the_slot_is_empty() {
        let mut before = eleven_from(100);
        before.push(person(200, 15));
        let mut after = eleven_from(100);
        after.push(person(200, -1));
        let server = bridge(before, after);
        let _env = BridgeEnv::set(server.addr());

        let reply = lineup_clear(&json!({"slot": 15})).unwrap();
        assert_eq!(reply["confirmed"], json!(true));
        assert_eq!(reply["changed"], json!(true));
        assert_eq!(reply["cleared"]["player_index"], json!(200));
        assert_eq!(reply["cleared"]["now"], json!(-1));
        let sent: Vec<_> = server
            .requests()
            .into_iter()
            .filter(|request| request["op"] == json!("send_event"))
            .collect();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["event_id"], json!(EVENT_CLEAR_PLAYER));
        assert_eq!(sent[0]["target"], json!({"bound": TEAM_TACTIC}));
        assert_eq!(sent[0]["value"], clear_value(15));
    }

    #[test]
    fn lineup_clear_that_does_not_show_is_not_confirmed() {
        let mut before = eleven_from(100);
        before.push(person(200, 15));
        let server = bridge(before.clone(), before);
        let _env = BridgeEnv::set(server.addr());
        let error = lineup_clear(&json!({"slot": 15})).unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert!(error.message.contains("slot 15"), "{}", error.message);
    }

    #[test]
    fn lineup_clear_of_an_empty_slot_sends_nothing() {
        let server = bridge(eleven_from(100), eleven_from(100));
        let _env = BridgeEnv::set(server.addr());
        let reply = lineup_clear(&json!({"slot": 15})).unwrap();
        assert_eq!(reply["changed"], json!(false));
        assert!(
            server
                .requests()
                .iter()
                .all(|request| request["op"] != json!("send_event"))
        );
    }

    #[test]
    fn lineup_clear_refuses_a_bad_slot_and_an_unbound_selection() {
        for bad in [json!({}), json!({"slot": -1}), json!({"slot": "GR"})] {
            assert_eq!(
                lineup_clear(&bad).unwrap_err().code,
                Code::InvalidArgument,
                "{bad}"
            );
        }
        let server = bridge(vec![], vec![]);
        let _env = BridgeEnv::set(server.addr());
        let error = lineup_clear(&json!({"slot": 3})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
    }

    #[test]
    fn quick_pick_is_confirmed_by_a_full_eleven() {
        let mut after = eleven_from(100);
        after.push(person(300, 12));
        after.push(person(301, 11));
        let server = bridge(vec![person(100, 0)], after);
        let _env = BridgeEnv::set(server.addr());

        let reply = quick_pick(&json!({})).unwrap();
        assert_eq!(reply["confirmed"], json!(true));
        assert_eq!(reply["changed"], json!(true));
        assert_eq!(reply["pitch"].as_array().unwrap().len(), 11);
        assert_eq!(reply["bench"][0]["player_index"], json!(301));
        let sent: Vec<_> = server
            .requests()
            .into_iter()
            .filter(|request| request["op"] == json!("send_event"))
            .collect();
        assert_eq!(sent[0]["event_id"], json!(EVENT_QUICK_PICK));
        assert_eq!(sent[0]["value"], Value::Null);
    }

    #[test]
    fn default_pick_on_two_native_targets_uses_one_observed_option_and_reads_back() {
        for (pick, clear) in [
            ("Quick Pick", "Clear Selection"),
            ("Escolha Rápida", "Limpar"),
        ] {
            let mut menu = false;
            let mut picked = false;
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                let el = |path, text, children: u32| json!({"path":path,"shown":true,"enabled":true,"text":text,"children":children});
                let result = match r["op"].as_str().unwrap() {
                    "squad_read" => json!({"people":if picked { eleven_from(100) } else {vec![]} }),
                    "send_event" => {
                        assert_eq!(r["report_ambiguity"], true);
                        json!({"event_id":43,"dispatched":false,"reason":"ambiguous_bound_target","target":{"type":TEAM_TACTIC,"candidates":2}})
                    }
                    "game_state" => json!({"open_panels":["FullScreenTeamSelection"]}),
                    "ui_find" => {
                        let rows = if r["name"] == QUICK_PICK_HOST {
                            vec![el("1/1", "", 1)]
                        } else if r["type"] == "SIDropdown" {
                            vec![el("1/1/1", "", 1)]
                        } else if r["name"] == FLOATING_MENU {
                            if menu { vec![el("2/1", "", 2)] } else { vec![] }
                        } else {
                            vec![el("2/1/0", clear, 0), el("2/1/1", pick, 0)]
                        };
                        json!({"complete":true,"matches":rows})
                    }
                    "ui_press" => {
                        if r["path"] == "1/1/1" {
                            assert!(!menu);
                            menu = true;
                        } else {
                            assert_eq!(r["path"], "2/1/1");
                            assert_eq!(r["exact_text"], pick);
                            assert!(!picked);
                            picked = true;
                        }
                        json!({"via":"SIButton"})
                    }
                    op => panic!("unexpected op {op}"),
                };
                json!({"id":id_of(line),"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let result = quick_pick(&json!({})).unwrap();
            assert_eq!(result["confirmed"], true);
            assert_eq!(result["pitch"].as_array().unwrap().len(), 11);
            let reqs = server.requests();
            assert_eq!(reqs.iter().filter(|r| r["op"] == "send_event").count(), 1);
            assert_eq!(reqs.iter().filter(|r| r["op"] == "ui_press").count(), 2);
        }
    }

    #[test]
    fn ambiguous_target_with_an_existing_popup_or_incomplete_search_never_clicks() {
        for complete in [true, false] {
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                let result = match r["op"].as_str().unwrap() {
                    "squad_read" => json!({"people":[]}),
                    "send_event" => {
                        json!({"event_id": 43,"dispatched":false,"reason":"ambiguous_bound_target","target":{"type":TEAM_TACTIC,"candidates":2}})
                    }
                    "game_state" => json!({"open_panels":["FullScreenTeamSelection"]}),
                    "ui_find" => {
                        json!({"complete":complete, "matches":[{"path":"0/popup","shown":true,"children":5}]})
                    }
                    op => panic!("must not use unrelated controls: {op}"),
                };
                json!({"id":id_of(line),"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            assert!(quick_pick(&json!({})).is_err());
            assert!(!server.requests().iter().any(|r| r["op"] == "ui_press"));
        }
    }

    #[test]
    fn unknown_dispatch_never_falls_back_to_clicks() {
        for result in [
            json!({"dispatched":false}),
            json!({"dispatched":false,"reason":"ambiguous_bound_target","event_id":43,"target":{"type":"wrong","candidates":2}}),
            Value::Null,
        ] {
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                match r["op"].as_str().unwrap() {
                    "squad_read"=>json!({"id":id_of(line),"ok":true,"result":{"people":[]}}),
                    "send_event" if result.is_null()=>json!({"id":id_of(line),"ok":false,"error":"ambiguous or failed; no proof of dispatch status"}),
                    "send_event"=>json!({"id":id_of(line),"ok":true,"result":result}),
                    op=>panic!("unexpected retry or UI access: {op}")
                }.to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            assert!(quick_pick(&json!({})).is_err());
            assert_eq!(server.requests().len(), 2);
        }
    }

    #[test]
    fn quick_pick_with_a_slot_left_empty_is_not_confirmed() {
        let mut after = eleven_from(100);
        after.remove(4);
        let server = bridge(vec![], after);
        let _env = BridgeEnv::set(server.addr());
        let error = quick_pick(&json!({})).unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert!(error.message.contains("10 of the 11"), "{}", error.message);
    }

    #[test]
    fn resolve_quick_pick_mode_handles_indices_aliases_and_labels() {
        let pt: Vec<String> = vec![
            "Escolha Rápida",
            "Escolher Sem Restrições",
            "Escolher Rotação do Plantel",
            "Escolher Jovens Promessas",
            "Gerir formação inicial da equipa",
            "Escolher funções",
            "Limpar",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Index(2), &pt),
            Some(2)
        );
        assert_eq!(resolve_quick_pick_mode(&QuickPickMode::Index(9), &pt), None);
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("rotate".into()), &pt),
            Some(2)
        );
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("youth".into()), &pt),
            Some(3)
        );
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("unrestricted".into()), &pt),
            Some(1)
        );
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("pick_roles".into()), &pt),
            Some(5)
        );
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("clear".into()), &pt),
            Some(6)
        );
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("Rotação do Plantel".into()), &pt),
            Some(2)
        );
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("nonexistent".into()), &pt),
            None
        );

        // Language-independent slot resolution on English labels.
        let en: Vec<String> = vec![
            "Quick Pick",
            "Pick Without Restrictions",
            "Pick Squad Rotation",
            "Pick Hot Prospects",
            "Manage Team Starting XI",
            "Pick Roles",
            "Clear Selection",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("rotate".into()), &en),
            Some(2)
        );
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("jovens promessas".into()), &en),
            Some(3)
        );
        assert_eq!(
            resolve_quick_pick_mode(&QuickPickMode::Label("limpar".into()), &en),
            Some(6)
        );
    }

    #[test]
    fn parse_quick_pick_mode_validates_types() {
        assert_eq!(parse_quick_pick_mode(&json!({})).unwrap(), None);
        assert_eq!(
            parse_quick_pick_mode(&json!({"mode": 3})).unwrap(),
            Some(QuickPickMode::Index(3))
        );
        assert_eq!(
            parse_quick_pick_mode(&json!({"mode": "rotate"})).unwrap(),
            Some(QuickPickMode::Label("rotate".into()))
        );
        assert_eq!(
            parse_quick_pick_mode(&json!({"mode": true}))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
    }
}
