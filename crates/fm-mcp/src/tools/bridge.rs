//! The `game_*` tools: each unpacks its arguments, sends one bridge op and names the next step
//! when the game refuses.
//!
//! Arguments arrive already checked against the input schema, so a default here is the schema's
//! own default, never a guess for an argument the caller forgot.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// Replace the generic next step of a refusal from the game, and keep transport failures as they
/// are (their next step is already about reaching the bridge).
fn refused(next_step: &'static str) -> impl Fn(ToolError) -> ToolError {
    move |error| {
        if error.code == Code::BackendError {
            error.next(next_step)
        } else {
            error
        }
    }
}

fn flag(arguments: &Value, name: &str, default: bool) -> bool {
    arguments
        .get(name)
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

fn integer(arguments: &Value, name: &str) -> Option<i64> {
    arguments.get(name).and_then(Value::as_i64)
}

fn text<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments.get(name).and_then(Value::as_str)
}

/// The `game_state` tool: the game's phase, flow state and open panels, read without acting.
pub fn game_state(_: &Value) -> ToolResult {
    bridge::game_state()
}

/// The Steam app id `game_launch` starts; `FM_STEAM_APP_ID` overrides it.
const DEFAULT_APP_ID: &str = "4530370";

/// Variables an Electron host (an agent harness, an editor) exports to its children that Steam's
/// Chromium-based `steamwebhelper` must not inherit.
const ELECTRON_VARIABLES: [&str; 4] = [
    "OZONE_PLATFORM",
    "ELECTRON_OZONE_PLATFORM_HINT",
    "ELECTRON_RUN_AS_NODE",
    "CHROME_DESKTOP",
];

/// The `steam -applaunch <app_id>` command `game_launch` spawns.
///
/// When this call is what starts Steam, Steam and its `steamwebhelper` inherit this server's
/// environment. Started from an agent harness, that environment carries Electron's Ozone variables
/// and a private `TMPDIR` deep in the harness's data folder; with such a `TMPDIR` (a 66-byte path)
/// `steamwebhelper` crashed and restarted every 10 s and the game never started (live 2026-12-09,
/// #165). So the Electron variables are removed and `TMPDIR` is `/tmp`. Steam also gets its own
/// process group, so a harness or `timeout` that kills the caller's group when the call ends does
/// not take Steam and the game with it.
pub(crate) fn steam_command(app_id: &str) -> std::process::Command {
    let mut command = std::process::Command::new("steam");
    command
        .args(["-applaunch", app_id])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    for name in ELECTRON_VARIABLES {
        command.env_remove(name);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.env("TMPDIR", "/tmp").process_group(0);
    }
    command
}

/// The `game_launch` tool: start the game through Steam and wait until its bridge answers.
///
/// A bridge that already answers means the game is running, and nothing is launched. Otherwise
/// `steam -applaunch` is spawned by [`steam_command`] with this server's environment (the display
/// variables decide which desktop the game opens on when Steam is started by this call) and the
/// bridge is pinged until it answers or `wait_seconds` pass. The reply never claims a running game
/// it did not reach.
pub fn game_launch(arguments: &Value) -> ToolResult {
    if let Ok(ping) = bridge::ping() {
        return Ok(json!({
            "launched": false,
            "already_running": true,
            "bridge": ping,
            "next_step": "Call game_state.",
        }));
    }
    let wait = integer(arguments, "wait_seconds")
        .unwrap_or(240)
        .clamp(10, 900) as u64;
    let app_id = std::env::var("FM_STEAM_APP_ID").unwrap_or_else(|_| DEFAULT_APP_ID.to_string());
    steam_command(&app_id).spawn().map_err(|error| {
        ToolError::new(
            Code::BackendUnavailable,
            Backend::GameBridge,
            format!("starting `steam -applaunch {app_id}` failed: {error}"),
            "Start Steam on this desktop, or start the game by hand and call game_state.",
        )
    })?;
    let started = std::time::Instant::now();
    while started.elapsed().as_secs() < wait {
        std::thread::sleep(std::time::Duration::from_secs(3));
        if let Ok(ping) = bridge::ping() {
            return Ok(json!({
                "launched": true,
                "already_running": false,
                "app_id": app_id,
                "elapsed_seconds": started.elapsed().as_secs(),
                "bridge": ping,
                "next_step": "Poll game_state until phase is main_menu, then call game_load_career.",
            }));
        }
    }
    Err(ToolError::new(
        Code::Timeout,
        Backend::GameBridge,
        format!(
            "steam -applaunch {app_id} was started but the game's bridge did not answer within {wait} s"
        ),
        "Check that the FmAgent plugin is installed and FM_BRIDGE_ADDR matches the game's \
         FM_BRIDGE_PORT, then call game_state.",
    ))
}

pub fn ui_tree(arguments: &Value) -> ToolResult {
    bridge::dump_ui_with(
        text(arguments, "under"),
        integer(arguments, "max_depth"),
        integer(arguments, "max_nodes"),
    )
    .map_err(refused(
        "Call game_state; the UI tree is only there once the game has drawn a screen.",
    ))
}

/// The `game_inbox_list` tool: the live inbox, optionally only the unread rows and a few of them.
///
/// `unread` always counts the unread rows the game reported, before `unread_only` and `limit`.
pub fn inbox_list(arguments: &Value) -> ToolResult {
    let unread_only = flag(arguments, "unread_only", false);
    let limit = integer(arguments, "limit").map(|limit| limit.max(1) as usize);
    let mut reply = bridge::inbox_list(
        flag(arguments, "detail", true),
        flag(arguments, "sender", true),
    )
    .map_err(refused(
        "Call game_state; the inbox is read only while a career is open (phase in_game).",
    ))?;
    let messages: Vec<Value> = reply
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let unread = |message: &Value| message.get("read").and_then(Value::as_bool) == Some(false);
    let unread_count = messages.iter().filter(|message| unread(message)).count();
    let kept: Vec<Value> = messages
        .into_iter()
        .filter(|message| !unread_only || unread(message))
        .take(limit.unwrap_or(usize::MAX))
        .collect();
    if let Some(object) = reply.as_object_mut() {
        object.insert("unread".into(), json!(unread_count));
        object.insert("returned".into(), json!(kept.len()));
        object.insert("messages".into(), Value::Array(kept));
    }
    Ok(reply)
}

pub fn inbox_options(arguments: &Value) -> ToolResult {
    bridge::inbox_options(
        integer(arguments, "index").unwrap_or_default(),
        flag(arguments, "chain", false),
    )
    .map_err(refused(
        "Pass chain=true and an index from game_inbox_list.",
    ))
}

pub fn inbox_respond(arguments: &Value) -> ToolResult {
    bridge::inbox_respond(
        integer(arguments, "index").unwrap_or_default(),
        integer(arguments, "option_index").unwrap_or_default(),
        flag(arguments, "confirm", false),
        flag(arguments, "accept_confirmation", false),
    )
    .map_err(refused(
        "Call game_inbox_options for the message and pick an option it reports as silent; pass apply: true.",
    ))
}

pub fn inbox_fields(_: &Value) -> ToolResult {
    bridge::inbox_fields().map_err(refused(
        "Call game_inbox_list first; the inbox must hold a message.",
    ))
}

pub fn game_continue(arguments: &Value) -> ToolResult {
    bridge::continue_game(
        integer(arguments, "times").unwrap_or(1),
        flag(arguments, "stop_on_match_day", true),
    )
    .map_err(refused(
        "Call game_state; continue needs a career open and a CanContinue flow state.",
    ))
}

pub fn reference_fields(arguments: &Value) -> ToolResult {
    let type_name = text(arguments, "type")
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let under = text(arguments, "under")
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let limit = integer(arguments, "limit");
    let bound = flag(arguments, "bound", false) || under.is_some() || limit.is_some();

    if bound {
        return bridge::bound_reference_fields(type_name, under, limit)
            .map_err(refused(
                "Open a screen in the running game and retry, optionally narrowing with type or under.",
            ))?
            .ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "the installed FmAgent.dll has no bound_reference_fields op",
                    "Build and install the current plugin (docs/developing.md), restart the game, and retry.",
                )
            });
    }

    let Some(reference_type) = type_name else {
        return Err(ToolError::invalid(
            "game_debug_reference_fields requires type unless bound is true",
            "Pass type (e.g. FM.UI.TacticReference) or set bound: true to inspect live bound references on the open screen.",
        ));
    };

    match bridge::reference_fields(reference_type) {
        Ok(reply) => Ok(reply),
        Err(error) if error.code == Code::BackendError => {
            if let Ok(Some(bound_reply)) =
                bridge::bound_reference_fields(Some(reference_type), None, None)
                && bound_reply
                    .get("type_count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    > 0
            {
                return Ok(bound_reply);
            }
            Err(refused(
                "Pass type as a full FM.UI reference type name, e.g. FM.UI.TacticReference, or set bound: true to inspect live bound references on the open screen.",
            )(error))
        }
        Err(error) => Err(error),
    }
}

pub fn board_requests(_: &Value) -> ToolResult {
    bridge::board_requests().map_err(refused(
        "Call game_state; board requests are read only while a career is open.",
    ))
}

pub fn load_career(arguments: &Value) -> ToolResult {
    bridge::load_career(text(arguments, "experiment")).map_err(refused(
        "Call game_state; loading needs phase main_menu with last_save_loadable true.",
    ))
}

/// The `game_event_log` tool: start, drain or stop the game's passive event log.
pub fn event_log(arguments: &Value) -> ToolResult {
    bridge::event_log(
        text(arguments, "action").unwrap_or("read"),
        flag(arguments, "ui", false),
        flag(arguments, "writes", false),
        flag(arguments, "contexts", false),
    )
    .map_err(refused(
        "Call game_event_log with action start before reading.",
    ))
}

pub fn tactics_set(arguments: &Value) -> ToolResult {
    let formation = text(arguments, "formation");
    let mentality = text(arguments, "mentality");
    let pressing_intensity = text(arguments, "pressing_intensity");
    let passing_directness = text(arguments, "passing_directness");
    let tempo = text(arguments, "tempo");
    if formation.is_none()
        && mentality.is_none()
        && pressing_intensity.is_none()
        && passing_directness.is_none()
        && tempo.is_none()
    {
        return Err(ToolError::invalid(
            "game_tactics_set requires at least one of formation, mentality, pressing_intensity, passing_directness, or tempo",
            "Pass at least one tactical field to change and call game_tactics_set again.",
        ));
    }
    let has_other_fields = formation.is_some()
        || pressing_intensity.is_some()
        || passing_directness.is_some()
        || tempo.is_some();
    let mut writes: Vec<Value> = Vec::new();
    let mut verified = true;
    if has_other_fields {
        let mut reply = bridge::tactics_set(
            formation,
            None,
            pressing_intensity,
            passing_directness,
            tempo,
        )
        .map_err(refused(
            "Open the tactics screen with game_open_panel, then retry.",
        ))?;
        if let Some(arr) = reply.get_mut("writes").and_then(Value::as_array_mut) {
            writes.append(arr);
        }
        verified &= reply
            .get("verified")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }
    if let Some(m) = mentality {
        let write = crate::game::tactics::set_mentality_ui(m)?;
        verified &= write
            .get("verified")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        writes.push(write);
    }
    Ok(json!({
        "writes": writes,
        "verified": verified,
    }))
}

/// The `game_people` tool: the persons the open screens have bound, with their identities.
pub fn people(arguments: &Value) -> ToolResult {
    bridge::people(text(arguments, "filter")).map_err(refused(
        "Open a screen that shows people (game_open_panel), then retry.",
    ))
}

/// The `game_open_panel` tool: open a loaded game-world panel by name, or list the loaded panels.
pub fn open_panel(arguments: &Value) -> ToolResult {
    bridge::open_tab(text(arguments, "panel")).map_err(refused(
        "Call game_open_panel without panel to list the loaded panels.",
    ))
}

/// The team selection screen, whose position records are the only part of the read that
/// delivers in FM27 (live 2026-12-01: the tactic's property channels time out either way).
const TEAM_SELECTION: &str = "FullScreenTeamSelection";

/// The `game_lineup_read` tool: the selection slots of the bound tactic.
///
/// The bridge's reply is unchanged: `verified: false` with `filled: null` is that read's honest
/// failure, not an empty lineup. With the team selection screen closed the bridge still answers,
/// with no slot at all, so that case is refused before the read.
pub fn lineup_read(_: &Value) -> ToolResult {
    if !crate::game::ui::open_panels()?
        .iter()
        .any(|panel| panel == TEAM_SELECTION)
    {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the team selection screen is not open, so the lineup has no slots to read",
            "Call game_open_panel with panel FullScreenTeamSelection, then retry; game_team_sheet reads the same lineup by name.",
        ));
    }
    let mut reply = bridge::lineup_read().map_err(refused(
        "Open FullScreenTeamSelection with game_open_panel, then retry.",
    ))?;
    if pitch_unread(&reply) {
        // The plugin's pitch source is absent on the first open after a tactic change; the
        // selection `game_people` reads is not.
        let plugin_pitch = reply["pitch"].take();
        let mut pitch = crate::game::lineup::pitch_from_selection()?;
        if let Some(note) = plugin_pitch.get("note").and_then(Value::as_str) {
            pitch["bridge_note"] = json!(note);
        }
        reply["pitch"] = pitch;
    }
    Ok(reply)
}

/// Whether the reply's `pitch` result found no record at all, as opposed to an unreadable one.
fn pitch_unread(reply: &Value) -> bool {
    let pitch = &reply["pitch"];
    pitch.get("total").is_none_or(Value::is_null)
        && pitch
            .get("slots")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty)
}

pub fn club_values(arguments: &Value) -> ToolResult {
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
    bridge::club_values(&properties).map_err(refused(
        "Call game_debug_reference_fields for the club's reference type to list the names it accepts.",
    ))
}

/// The `game_ui_find` tool: the live UI elements that match, with the paths the other `game_ui_*`
/// tools take.
pub fn ui_find(arguments: &Value) -> ToolResult {
    let mut query = serde_json::Map::new();
    for name in ["text", "name", "type", "under"] {
        if let Some(value) = text(arguments, name) {
            query.insert(name.into(), json!(value));
        }
    }
    query.insert(
        "limit".into(),
        json!(integer(arguments, "limit").unwrap_or(50)),
    );
    bridge::ui_find(query).map_err(refused(
        "Pass at least one of text, name, type or under; an under path comes from an earlier game_ui_find.",
    ))
}

/// The `game_ui_press` tool: press one element's game control, by a path `game_ui_find` reported.
pub fn ui_press(arguments: &Value) -> ToolResult {
    if let Some(link) = arguments.get("link").and_then(Value::as_u64) {
        return bridge::ui_follow_link(
            text(arguments, "path").unwrap_or_default(),
            text(arguments, "expect"),
            link,
        )
        .map_err(refused(
            "Pass the path of an SIText from game_ui_find whose text holds that <link=\"n\"> tag.",
        ));
    }
    if flag(arguments, "toggle", false) {
        return bridge::ui_toggle_row(
            text(arguments, "path").unwrap_or_default(),
            text(arguments, "expect"),
        )
        .map_err(refused(
            "Pass the path of a table row (or an element inside one) from game_ui_find; toggle presses nothing else.",
        ));
    }
    bridge::ui_press(
        text(arguments, "path").unwrap_or_default(),
        text(arguments, "expect"),
        flag(arguments, "submit_event", false),
    )
    .map_err(refused(
        "Call game_ui_find again for a fresh path; pass submit_event=true for an element with no control.",
    ))
}

pub fn ui_hover(arguments: &Value) -> ToolResult {
    bridge::ui_hover(
        text(arguments, "path").unwrap_or_default(),
        text(arguments, "expect"),
    )
    .map_err(refused("Call game_ui_find again for a fresh path."))
}

/// The `game_ui_pointer` tool: a synthetic pointer click or drag sent in one frame (it did not
/// move the set-piece screens, which take [`crate::game::bridge::pointer_gesture`]).
pub fn ui_pointer(arguments: &Value) -> ToolResult {
    let action = text(arguments, "action").unwrap_or_default();
    let to_path = text(arguments, "to_path");
    if !matches!(action, "click" | "drag") {
        return Err(ToolError::invalid(
            format!("unknown action {action:?}"),
            "Pass action as click or drag.",
        ));
    }
    if (action == "drag") != to_path.is_some() {
        return Err(ToolError::invalid(
            "to_path goes with action drag, and only with it",
            "Pass to_path (the drop target's path) for drag; leave it out for click.",
        ));
    }
    bridge::ui_pointer_required(
        text(arguments, "path").unwrap_or_default(),
        text(arguments, "expect"),
        action,
        to_path,
        arguments.get("steps").and_then(Value::as_u64),
        flag(arguments, "click_event", false),
    )
    .map_err(refused(
        "Call game_ui_find again for a fresh path; read the effect back with game_ui_find.",
    ))
}

/// The `game_ui_set_value` tool: set a field's value, or scroll a scroll view.
pub fn ui_set_value(arguments: &Value) -> ToolResult {
    bridge::ui_set_value(
        text(arguments, "path").unwrap_or_default(),
        arguments.get("value").cloned().unwrap_or(Value::Null),
    )
    .map_err(refused(
        "Call game_ui_find for the field's path (type TextField, SILongField, IntegerField, Slider, SliderInt, Toggle or a ScrollView) and retry.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(command: &std::process::Command) -> Vec<(String, Option<String>)> {
        command
            .get_envs()
            .map(|(name, value)| {
                (
                    name.to_string_lossy().into_owned(),
                    value.map(|value| value.to_string_lossy().into_owned()),
                )
            })
            .collect()
    }

    #[test]
    fn steam_command_launches_the_app_id() {
        let command = steam_command("4530370");
        assert_eq!(command.get_program(), "steam");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["-applaunch", "4530370"]);
    }

    #[test]
    fn steam_command_drops_the_electron_variables() {
        let env = env_of(&steam_command("4530370"));
        for name in ELECTRON_VARIABLES {
            assert!(
                env.contains(&(name.to_string(), None)),
                "{name} is not removed: {env:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn steam_command_uses_the_system_temp_folder() {
        let env = env_of(&steam_command("4530370"));
        assert!(env.contains(&("TMPDIR".to_string(), Some("/tmp".to_string()))));
    }

    #[test]
    fn tactics_set_requires_at_least_one_field() {
        let err = tactics_set(&json!({})).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        assert!(err.message.contains("at least one"), "{}", err.message);
    }

    #[test]
    fn tactics_set_accepts_mentality_without_formation() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let stage = AtomicUsize::new(0); // 0 = closed (Positiva), 1 = popup open, 2 = Equilibrada
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            match req["op"].as_str() {
                Some("game_state") => json!({
                    "id": id, "ok": true,
                    "result": {"open_panels": ["TacticalPlannerTool"], "phase": "in_game"}
                })
                .to_string(),
                Some("ui_find") => {
                    let name = req.get("name").and_then(Value::as_str);
                    let typ = req.get("type").and_then(Value::as_str);
                    let under = req.get("under").and_then(Value::as_str);
                    let cur = stage.load(Ordering::SeqCst);
                    let matches = match (name, typ, under) {
                        (None, Some("SIText"), None) => vec![
                            json!({"path": "0/p/n", "name": "number", "type": "SIText", "shown": true, "text": "1", "ancestors": ["active", "tactics-picker"]}),
                            json!({"path": "0/p/l", "name": "text", "type": "SIText", "shown": true, "text": "4-3-3", "ancestors": ["text-icon", "active", "tactics-picker"]}),
                        ],
                        (Some("mentality-tweaked-state"), _, _) => vec![
                            json!({"path": "0/m", "name": "mentality-tweaked-state", "type": "SIStyleSetter", "shown": true, "enabled": true}),
                        ],
                        (Some("primary-text"), Some("SIText"), Some("0/m")) => {
                            let txt = if cur >= 2 { "Equilibrada" } else { "Positiva" };
                            vec![
                                json!({"path": "0/m/t", "name": "primary-text", "type": "SIText", "shown": true, "text": txt}),
                            ]
                        }
                        (None, Some("SIButton"), Some("0/m")) => vec![
                            json!({"path": "0/m/b", "name": "button", "type": "SIButton", "button": true, "shown": true, "enabled": true}),
                        ],
                        (Some("MentalitiesEditCardOptionList"), _, _) if cur == 1 => vec![
                            json!({"path": "0/list", "name": "MentalitiesEditCardOptionList", "type": "VisualElement", "shown": true, "children": 7}),
                        ],
                        (Some("title"), Some("SIText"), Some("0/list")) if cur == 1 => {
                            let labels = [
                                "Muito Defensiva",
                                "Defensiva",
                                "Cautelosa",
                                "Equilibrada",
                                "Positiva",
                                "Atacante",
                                "Muito Atacante",
                            ];
                            labels
                                .iter()
                                .enumerate()
                                .map(|(i, l)| json!({"path": format!("0/list/{i}"), "name": "title", "type": "SIText", "shown": true, "text": l}))
                                .collect()
                        }
                        _ => vec![],
                    };
                    json!({"id": id, "ok": true, "result": {"matches": matches}}).to_string()
                }
                Some("ui_press") => {
                    let path = req["path"].as_str().unwrap_or("");
                    if path == "0/m/b" {
                        stage.store(1, Ordering::SeqCst);
                    } else if path == "0/list/3" {
                        stage.store(2, Ordering::SeqCst);
                    }
                    json!({"id": id, "ok": true, "result": {"pressed": true}}).to_string()
                }
                other => panic!("unexpected op in mentality test: {other:?}"),
            }
        });
        let _env = BridgeEnv::set(server.addr());
        let out = tactics_set(&json!({"mentality": "balanced"})).unwrap();
        assert_eq!(out["verified"], json!(true));
        assert_eq!(out["writes"][0]["field"], json!("mentality"));
        assert_eq!(out["writes"][0]["before"], json!("Positiva"));
        assert_eq!(out["writes"][0]["after"], json!("Equilibrada"));
        assert_eq!(out["writes"][0]["changed"], json!(true));
    }
}
