//! The bridge-backed tools: ping, the UI tree, and the inbox's read and gated reply ops.
//!
//! Arguments are unpacked here so the dispatch in [`super::call`] stays a table.

use serde_json::{Value, json};

use crate::bridge;

fn text(value: Value) -> String {
    value.to_string()
}

pub fn ping() -> Result<String, String> {
    bridge::ping().map(text)
}

/// The `game_state` tool: the game's phase, flow state and open panels, read without acting.
pub fn game_state() -> Result<String, String> {
    bridge::game_state().map(text)
}

/// The Steam app id `game_launch` starts; `FM_STEAM_APP_ID` overrides it.
const DEFAULT_APP_ID: &str = "4530370";

/// The `game_launch` tool: start the game through Steam and wait until its bridge answers.
///
/// A bridge that already answers means the game is running, and nothing is launched. Otherwise
/// `steam -applaunch` is spawned with this server's environment (the display variables decide
/// which desktop the game opens on when Steam is started by this call) and the bridge is pinged
/// until it answers or `wait_seconds` pass. The reply never claims a running game it did not reach.
pub fn game_launch(arguments: &Value) -> Result<String, String> {
    if let Ok(ping) = bridge::ping() {
        return Ok(json!({"launched": false, "already_running": true, "bridge": ping}).to_string());
    }
    let wait = arguments
        .get("wait_seconds")
        .and_then(Value::as_u64)
        .unwrap_or(240)
        .clamp(10, 900);
    let app_id = std::env::var("FM_STEAM_APP_ID").unwrap_or_else(|_| DEFAULT_APP_ID.to_string());
    std::process::Command::new("steam")
        .args(["-applaunch", &app_id])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("starting `steam -applaunch {app_id}` failed: {error}"))?;
    let started = std::time::Instant::now();
    while started.elapsed().as_secs() < wait {
        std::thread::sleep(std::time::Duration::from_secs(3));
        if let Ok(ping) = bridge::ping() {
            return Ok(json!({
                "launched": true,
                "app_id": app_id,
                "elapsed_seconds": started.elapsed().as_secs(),
                "bridge": ping,
                "next": "poll game_state until phase is main_menu, then fm_load_career",
            })
            .to_string());
        }
    }
    Err(format!(
        "steam -applaunch {app_id} was started but the game's bridge did not answer within {wait} s; \
         check that the FmAgent plugin is installed and FM_BRIDGE_ADDR matches the game's FM_BRIDGE_PORT"
    ))
}

pub fn dump_ui() -> Result<String, String> {
    bridge::dump_ui().map(text)
}

pub fn inbox_list(arguments: &Value) -> Result<String, String> {
    let detail = arguments
        .get("detail")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let sender = arguments
        .get("sender")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    bridge::inbox_list(detail, sender).map(text)
}

/// The `inbox_list` tool: the same live inbox as `game_inbox`, triaged.
///
/// `unread_only` keeps only rows the game still reports as unread and `limit` truncates after
/// the filter; both are answered from the one `inbox_list` op the bridge already serves. There
/// is no category in what the op reads, so a category other than `all` is refused rather than
/// guessed — `game_inbox_fields` is where a caller discovers what a row does expose.
pub fn inbox_triage(arguments: &Value) -> Result<String, String> {
    let unread_only = arguments
        .get("unread_only")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let category = arguments
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("all");
    let limit = arguments
        .get("limit")
        .and_then(Value::as_i64)
        .unwrap_or(20)
        .clamp(1, 100) as usize;
    if category != "all" {
        return Err(
            "inbox_list cannot filter by category: the live inbox row carries no category the \
             bridge reads, and guessing one from the title would invent answers; \
             game_inbox_fields lists the properties a row does expose"
                .into(),
        );
    }
    let mut reply = crate::bridge::inbox_list(true, false)?;
    let unread = reply
        .get("messages")
        .and_then(Value::as_array)
        .map(|messages| {
            messages
                .iter()
                .filter(|message| message.get("read").and_then(Value::as_bool) == Some(false))
                .count()
        })
        .unwrap_or(0);
    let kept: Vec<Value> = reply
        .get("messages")
        .and_then(Value::as_array)
        .map(|messages| {
            messages
                .iter()
                .filter(|message| {
                    !unread_only || message.get("read").and_then(Value::as_bool) == Some(false)
                })
                .take(limit)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if let Some(object) = reply.as_object_mut() {
        object.insert("unread".into(), json!(unread));
        object.insert("returned".into(), json!(kept.len()));
        object.insert("unread_only".into(), json!(unread_only));
        object["messages"] = Value::Array(kept);
    }
    Ok(reply.to_string())
}

pub fn inbox_options(arguments: &Value) -> Result<String, String> {
    let index = arguments.get("index").and_then(Value::as_i64).unwrap_or(0);
    let chain = arguments
        .get("chain")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    bridge::inbox_options(index, chain).map(text)
}

pub fn inbox_respond(arguments: &Value) -> Result<String, String> {
    let index = arguments.get("index").and_then(Value::as_i64).unwrap_or(0);
    let option_index = arguments
        .get("option_index")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let accept_confirmation = arguments
        .get("accept_confirmation")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    bridge::inbox_respond(index, option_index, confirm, accept_confirmation).map(text)
}

pub fn inbox_fields() -> Result<String, String> {
    bridge::inbox_fields().map(text)
}

pub fn fm_continue(arguments: &Value) -> Result<String, String> {
    let times = arguments.get("times").and_then(Value::as_i64).unwrap_or(1);
    let stop_on_match_day = arguments
        .get("stop_on_match_day")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    bridge::continue_game(times, stop_on_match_day).map(text)
}

pub fn reference_fields(arguments: &Value) -> Result<String, String> {
    let reference_type = arguments
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    bridge::reference_fields(reference_type).map(text)
}

pub fn board_requests() -> Result<String, String> {
    bridge::board_requests().map(text)
}

pub fn load_career() -> Result<String, String> {
    bridge::load_career().map(text)
}

/// The `fm_save` tool: save the open career to its own file, without a click or a shortcut.
///
/// The reply is the dispatch, not the bytes: the game writes the save after the call returns, so
/// the tool points at `saves_list` for the file it will have written.
pub fn save_game() -> Result<String, String> {
    bridge::save_game().map(text)
}

/// The `lineup_set` tool: put a player, by identity, into a slot, by its team selection index.
pub fn lineup_set(arguments: &Value) -> Result<String, String> {
    let identity = arguments
        .get("player")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let slot = arguments
        .get("slot")
        .and_then(Value::as_i64)
        .ok_or("slot is required: the TeamSelectionIndex lineup_read reports for the slot")?;
    bridge::lineup_set(identity, slot).map(text)
}

/// The `game_events` tool: start, drain or stop the game's passive event log.
///
/// One tool rather than three because the ring is one: `start` installs the hooks and clears it,
/// `read` drains it, `stop` unhooks and returns the remainder. An action outside those three is
/// refused before anything reaches the game.
pub fn event_log(arguments: &Value) -> Result<String, String> {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("read");
    bridge::event_log(action).map(text)
}

pub fn tactics_set(arguments: &Value) -> Result<String, String> {
    bridge::tactics_set(
        arguments.get("formation").and_then(Value::as_str),
        arguments.get("mentality").and_then(Value::as_str),
        arguments.get("pressing_intensity").and_then(Value::as_str),
        arguments.get("passing_directness").and_then(Value::as_str),
        arguments.get("tempo").and_then(Value::as_str),
    )
    .map(text)
}

/// The `game_people` tool: the persons the open screens have bound, with their identities.
pub fn people(arguments: &Value) -> Result<String, String> {
    bridge::people(arguments.get("filter").and_then(Value::as_str)).map(text)
}

/// The `game_open_panel` tool: open a loaded game-world panel by name, or list the loaded panels.
pub fn open_tab(arguments: &Value) -> Result<String, String> {
    bridge::open_tab(arguments.get("panel").and_then(Value::as_str)).map(text)
}

/// The `quick_pick` tool: the game's own quick pick, sent with the bound tactic.
///
/// It takes no arguments because the tactic is the one the screen has bound, not a slot number.
/// The reply is the dispatch itself; it does not verify the slots.
pub fn quick_pick() -> Result<String, String> {
    bridge::quick_pick().map(text)
}

/// The `lineup_read` tool: pitch bindings and property-channel diagnostics from the bound tactic.
///
/// It takes no arguments because the tactic is the one the screen has bound. The reply is the
/// bridge's own, unchanged: the per-property `reads` say what each channel delivered, and
/// `verified: false` with `filled: null` is that read's honest failure, not an empty lineup.
pub fn lineup_read() -> Result<String, String> {
    bridge::lineup_read().map(text)
}

pub fn club_values(arguments: &Value) -> Result<String, String> {
    let properties: Vec<String> = arguments
        .get("properties")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    bridge::club_values(&properties).map(text)
}
