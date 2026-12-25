//! The in-process bridge to the running game.
//!
//! A BepInEx plugin inside the game listens on the loopback interface. The transport is TCP rather than
//! a Unix socket because Wine's `AF_UNIX` support is unreliable and the same client works unchanged
//! against a real Windows machine. Nothing here injects a DLL: the plugin runs in the game's own
//! managed runtime (ADR 0008). The exchange is one JSON object per line: a request
//! `{"id": 7, "op": "ping", ...}` and a reply `{"id": 7, "ok": true, "result": ...}` or
//! `{"id": 7, "ok": false, "error": "..."}`.
//!
//! The client is deliberately generic: it carries any op and any extra fields, and hands back the
//! parsed `result`, so a new op on the game side needs no change here.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::reply::{Backend, Code, ToolError};

/// Environment variable holding another address instead of the default.
pub const ADDR_ENV: &str = "FM_BRIDGE_ADDR";

/// Where the bridge listens when the environment says nothing.
pub const DEFAULT_ADDR: &str = "127.0.0.1:27127";

/// How long a connect attempt may take. The bridge listens locally, so this only guards against a
/// half-open port.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// How long a reply may take. A UI tree dump walks thousands of elements through IL2CPP, and the
/// whole walk happens in one request on the game's frame thread.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

/// Request ids for this process. Every call takes the next value, so no two calls share one.
static NEXT_ID: AtomicI64 = AtomicI64::new(1);

/// Optional runtime override set by in-process consumers such as the desktop app.
static ADDR_OVERRIDE: Mutex<Option<String>> = Mutex::new(None);

/// Override the bridge address for this process (`None` or blank restores env/default resolution).
pub fn set_addr_override(addr: Option<String>) {
    let cleaned = addr
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let mut guard = ADDR_OVERRIDE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = cleaned;
}

/// The active runtime override, if one has been set.
pub fn addr_override() -> Option<String> {
    ADDR_OVERRIDE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// The address the bridge listens on: runtime override, then [`ADDR_ENV`], then [`DEFAULT_ADDR`].
pub fn addr() -> String {
    if let Some(override_addr) = addr_override() {
        return override_addr;
    }
    std::env::var(ADDR_ENV)
        .ok()
        .filter(|addr| !addr.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_ADDR.to_string())
}

/// Send one request and return the parsed `result`.
///
/// `fields` carries the op-specific fields; `id` and `op` are set here. An `ok: false` reply becomes
/// a `backend_error` carrying the game's own text; the tool that sent the op knows the next step
/// and replaces the generic one. A transport failure is `backend_unavailable` (or `timeout`) and
/// names the address, because the usual cause is that the game, and with it the bridge, is not
/// running.
pub fn request(op: &str, fields: Map<String, Value>) -> Result<Value, ToolError> {
    let addr = addr();
    let mut request = fields;
    request.insert("id".into(), json!(NEXT_ID.fetch_add(1, Ordering::Relaxed)));
    request.insert("op".into(), json!(op));
    exchange(&addr, op, &Value::Object(request).to_string())
}

/// Connect, write the request line, read one reply line and decode it.
fn exchange(addr: &str, op: &str, request: &str) -> Result<Value, ToolError> {
    let stream = connect(addr)?;
    stream
        .set_read_timeout(Some(REPLY_TIMEOUT))
        .map_err(|error| unavailable(addr, error))?;
    stream
        .set_write_timeout(Some(REPLY_TIMEOUT))
        .map_err(|error| unavailable(addr, error))?;

    let mut line = String::with_capacity(request.len() + 1);
    line.push_str(request);
    line.push('\n');
    (&stream)
        .write_all(line.as_bytes())
        .map_err(|error| unavailable(addr, error))?;

    let mut reply = String::new();
    BufReader::new(&stream)
        .read_line(&mut reply)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => timed_out(addr, op),
            _ => unavailable(addr, error),
        })?;
    decode(addr, op, &reply)
}

/// The ops that only read: repeating one after a timeout cannot change the game.
const READ_ONLY_OPS: [&str; 18] = [
    "binding_value",
    "bound_reference_fields",
    "club_values",
    "ping",
    "game_state",
    "dump_ui",
    "inbox_list",
    "inbox_options",
    "inbox_fields",
    "list_subtabs",
    "reference_fields",
    "board_requests",
    "lineup_read",
    "squad_read",
    "staff_adverts_list",
    "ui_find",
    "work_permit_read",
    "newgen_flags",
];

/// A reply that did not come in time. A read is safe to repeat; a write may have run in the game
/// before the reply was late (a press that sent an offer), so it is not retryable as it stands.
fn timed_out(addr: &str, op: &str) -> ToolError {
    let message = format!(
        "the game bridge at {addr} took op {op:?} but did not answer within {} s",
        REPLY_TIMEOUT.as_secs()
    );
    if READ_ONLY_OPS.contains(&op) {
        return ToolError::new(
            Code::Timeout,
            Backend::GameBridge,
            message,
            "Call game_state to see whether the game is busy, then retry.",
        );
    }
    let mut error = ToolError::new(
        Code::Timeout,
        Backend::GameBridge,
        format!("{message}; the action may already have run in the game"),
        "Read the screen or the inbox to see whether it took effect before repeating it.",
    )
    .with_details(json!({ "op": op, "may_have_run": true }));
    error.retryable = false;
    error
}

/// Connect to the first address the name resolves to that accepts, within [`CONNECT_TIMEOUT`] each.
fn connect(addr: &str) -> Result<TcpStream, ToolError> {
    let addresses = addr.to_socket_addrs().map_err(|error| {
        ToolError::new(
            Code::BackendUnavailable,
            Backend::GameBridge,
            format!("the game bridge address {addr:?} is not host:port: {error}"),
            format!("Set {ADDR_ENV} to host:port, e.g. {DEFAULT_ADDR}."),
        )
    })?;
    let mut last = None;
    for address in addresses {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = Some(error),
        }
    }
    Err(unavailable(
        addr,
        last.map_or_else(
            || "it resolved to no address".to_string(),
            |error| error.to_string(),
        ),
    ))
}

/// Parse one reply line: `ok: true` yields `result`, `ok: false` yields the game's error.
fn decode(addr: &str, op: &str, line: &str) -> Result<Value, ToolError> {
    let reply: Value = serde_json::from_str(line.trim()).map_err(|error| {
        unavailable(
            addr,
            format!("its reply was not one JSON object: {error} ({line:?})"),
        )
    })?;
    match reply.get("ok").and_then(Value::as_bool) {
        Some(true) => Ok(reply.get("result").cloned().unwrap_or(Value::Null)),
        Some(false) => Err(ToolError::new(
            Code::BackendError,
            Backend::GameBridge,
            reply
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("the game bridge reported an error with no message"),
            "Call game_state to see where the game is, then retry.",
        )
        .with_details(json!({ "op": op }))),
        None => Err(unavailable(
            addr,
            format!("it answered {reply}, which is not a bridge reply: it has no boolean \"ok\""),
        )),
    }
}

/// A failure that names the address, since an absent game is the likely cause.
fn unavailable(addr: &str, error: impl std::fmt::Display) -> ToolError {
    ToolError::new(
        Code::BackendUnavailable,
        Backend::GameBridge,
        format!("the game bridge at {addr} is not answering: {error}"),
        format!(
            "Start the game with game_launch (the FmAgent plugin must be installed), or set \
             {ADDR_ENV} if the bridge listens elsewhere."
        ),
    )
}

/// Ask the bridge whether it is alive; the game fills in the result.
pub fn ping() -> Result<Value, ToolError> {
    request("ping", Map::new())
}

/// Where the game is: `phase` (`in_game`, `in_match`, `main_menu`, `not_ready`), the continue flow
/// state when a career is open, the match screen during a match, and the panels the game reports open. Read-only: it never continues the game.
pub fn game_state() -> Result<Value, ToolError> {
    request("game_state", Map::new())
}

/// Dump the game's UI as a JSON tree of windows, panels and controls.
pub fn dump_ui() -> Result<Value, ToolError> {
    dump_ui_with(None, None, None)
}

/// Dump the game's UI as a JSON tree, optionally scoped below `under` (an element path such as
/// `"0/1/2"` or a panel/element name or prefix) and budgeted by `max_depth` (clamped `1..=32`)
/// and `max_nodes` (clamped `100..=10000`). Omitting all three sends an empty request for
/// backwards compatibility with older plugins (#404).
pub fn dump_ui_with(
    under: Option<&str>,
    max_depth: Option<i64>,
    max_nodes: Option<i64>,
) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    if let Some(under) = under.map(str::trim).filter(|value| !value.is_empty()) {
        fields.insert("under".into(), json!(under));
    }
    if let Some(max_depth) = max_depth {
        fields.insert("max_depth".into(), json!(max_depth.clamp(1, 32)));
    }
    if let Some(max_nodes) = max_nodes {
        fields.insert("max_nodes".into(), json!(max_nodes.clamp(100, 10000)));
    }
    request("dump_ui", fields)
}

/// What the plugin answers when the game did not hand its inbox over in time: the list channel
/// was not delivered within the reader's 4 s, the reader outlasted the bridge's 20 s, or the
/// reader a late request left behind is still running. The plugin's reader waits on the game's
/// own frames and data channels, so a game busy with a long day (deadline day, a match round)
/// answers this way; live on 2026-12-07 two advances failed on it.
const INBOX_LATE: [&str; 4] = [
    "complete inbox was not delivered",
    "did not finish the request in time",
    "another inbox request is still running",
    "previous inbox request was abandoned",
];

/// Reads of the inbox made before a late one is reported.
const INBOX_READ_TRIES: u32 = 4;

/// The wait between them. The plugin abandons a reader after 15 s, so by the time a 20 s reply
/// arrives the next request takes over at once; a list that was not delivered needs the game to
/// get on.
#[cfg(not(test))]
const INBOX_RETRY_PAUSE: Duration = Duration::from_secs(3);
#[cfg(test)]
const INBOX_RETRY_PAUSE: Duration = Duration::from_millis(1);

/// Whether `error` is the plugin saying the game did not hand its inbox over in time.
pub fn inbox_late(error: &ToolError) -> bool {
    error.code == Code::BackendError && INBOX_LATE.iter().any(|late| error.message.contains(late))
}

/// One read-only inbox op, repeated while the game is late handing the inbox over. Only reads go
/// through here: a response repeated after a late reply could answer a message twice.
fn read_inbox(op: &str, fields: Map<String, Value>) -> Result<Value, ToolError> {
    let mut tries = 1;
    loop {
        match request(op, fields.clone()) {
            Err(error) if inbox_late(&error) && tries < INBOX_READ_TRIES => {
                tries += 1;
                std::thread::sleep(INBOX_RETRY_PAUSE);
            }
            Err(mut error) if inbox_late(&error) => {
                error.message = format!("{} ({tries} reads)", error.message);
                error.next_step =
                    "The game is busy: call game_state until is_processing is false, then retry."
                        .into();
                return Err(error);
            }
            other => return other,
        }
    }
}

/// The manager's inbox: every message with the fields the game exposes, read-only.
///
/// `detail` adds the secondary fields (importance, time, deadline, attachments) and `sender` adds
/// the person reference with its name and job. Both cost extra channel opens in the game, so the
/// caller opts in.
pub fn inbox_list(detail: bool, sender: bool) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    if detail {
        fields.insert("detail".into(), Value::Bool(true));
    }
    if sender {
        fields.insert("sender".into(), Value::Bool(true));
    }
    read_inbox("inbox_list", fields)
}

/// Single dispatch only: never retry a write when the bridge loses its reply.
pub(super) fn inbox_mark(id: &str, action: &str) -> Result<Value, ToolError> {
    let fields = Map::from_iter([
        ("message_id".into(), json!(id)),
        ("action".into(), json!(action)),
        ("confirm".into(), json!(true)),
    ]);
    request("inbox_mark", fields)
}

/// The response options one inbox message offers.
///
/// `chain` must be true: walking the native chain is still experimental, and the plugin rejects
/// false before it touches the game.
pub fn inbox_options(index: i64, chain: bool) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("index".into(), json!(index));
    fields.insert("chain".into(), json!(chain));
    read_inbox("inbox_options", fields)
}

/// Dispatch one response option of one news message.
///
/// This writes to the game: the plugin sends the native silent news reply (protocol event 27) for
/// the option at `option_index`. `confirm` must be true or the plugin rejects the request before it
/// touches the game, and `accept_confirmation` allows an option the game would otherwise confirm
/// with a popup. The fields are passed through unchanged so the plugin makes the decision.
pub fn inbox_respond(
    index: i64,
    option_index: i64,
    confirm: bool,
    accept_confirmation: bool,
) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("index".into(), json!(index));
    fields.insert("option_index".into(), json!(option_index));
    fields.insert("confirm".into(), json!(confirm));
    fields.insert("accept_confirmation".into(), json!(accept_confirmation));
    request("inbox_respond", fields)
}

/// Every property the game exposes for one inbox message, for discovering the rest.
pub fn inbox_fields() -> Result<Value, ToolError> {
    inbox_fields_at(0)
}

/// Press the game's Continue button once or a few times and report where the flow stopped.
///
/// This writes to the game: it advances the calendar. `times` is the number of consecutive
/// continues; the game's own flow stops the run at the next event or match day, and the reply
/// names the flow state it settled in. The bridge clamps `times` and refuses to cross a match
/// day, so the plugin stays the one that decides what is too much.
pub fn continue_game(times: i64, stop_on_match_day: bool) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("times".into(), json!(times));
    fields.insert("stop_on_match_day".into(), json!(stop_on_match_day));
    request("continue_game", fields)
}

/// List the property names one `FM.UI` reference type exposes in the running game.
///
/// The discovery instrument: property names are runtime strings no dump carries, so what a
/// board, club or transfer reference can answer is learned by asking the game itself. The
/// plugin only resolves the type's live instance and enumerates it — read-only, no channels.
pub fn reference_fields(reference_type: &str) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("type".into(), json!(reference_type));
    request("reference_fields", fields)
}

/// Read-only `bound_reference_fields` discovery op (#404): inspect live bound
/// `FM.UI.*Reference` instances on the open screen and return each type's `GetProperties()` and
/// `GetContexts()` without opening property channels. Returns `Ok(None)` on an older bridge that
/// predates `bound_reference_fields`.
pub fn bound_reference_fields(
    reference_type: Option<&str>,
    under: Option<&str>,
    limit: Option<i64>,
) -> Result<Option<Value>, ToolError> {
    let mut fields = Map::new();
    if let Some(reference_type) = reference_type
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        fields.insert("type".into(), json!(reference_type));
    }
    if let Some(under) = under.map(str::trim).filter(|value| !value.is_empty()) {
        fields.insert("under".into(), json!(under));
    }
    if let Some(limit) = limit {
        fields.insert("limit".into(), json!(limit.clamp(1, 2000)));
    }
    match request("bound_reference_fields", fields) {
        Ok(reply) => Ok(Some(reply)),
        Err(error)
            if error.code == Code::BackendError
                && error.message
                    == "NotSupportedException: unknown op 'bound_reference_fields'" =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Read-only `list_subtabs` discovery op (#404): enumerate loaded primary/secondary tabs,
/// addressable GUIDs, entity subtab maps, and bookmarks from FM27 runtime state without loading
/// addressables or dispatching events. Returns `Ok(None)` on an older bridge that predates
/// `list_subtabs`.
pub fn list_subtabs(
    scope: Option<&str>,
    filter: Option<&str>,
    limit: Option<i64>,
) -> Result<Option<Value>, ToolError> {
    let mut fields = Map::new();
    if let Some(scope) = scope.map(str::trim).filter(|value| !value.is_empty()) {
        fields.insert("scope".into(), json!(scope));
    }
    if let Some(filter) = filter.map(str::trim).filter(|value| !value.is_empty()) {
        fields.insert("filter".into(), json!(filter));
    }
    if let Some(limit) = limit {
        fields.insert("limit".into(), json!(limit.clamp(1, 2000)));
    }
    match request("list_subtabs", fields) {
        Ok(reply) => Ok(Some(reply)),
        Err(error)
            if error.code == Code::BackendError
                && error.message == "NotSupportedException: unknown op 'list_subtabs'" =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Read the board requests the managed club currently carries, through the club chain.
///
/// The chain is the options walk's shape: one channel per link (manager → club → requests),
/// every link budgeted, every channel closed before the reply. An empty list with a note
/// naming the link that failed is the read's honest failure; a watchdog abort is an error.
pub fn board_requests() -> Result<Value, ToolError> {
    request("board_requests", Map::new())
}

/// Read named property values of the managed club, live, one channel per name.
///
/// The names come from `game_debug_reference_fields`' discovery; the bridge caps the list and
/// reports a name the club does not accept instead of answering it with a made-up null.
pub fn club_values(properties: &[String]) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert(
        "properties".into(),
        Value::Array(properties.iter().map(|name| json!(name)).collect()),
    );
    request("club_values", fields)
}

/// Load the career the main menu offers as the most recent one.
///
/// This is the click the restarts needed: the op refuses while a career is loaded, otherwise it
/// dispatches the game's own last-save load and reports it. The load runs in the game over tens
/// of seconds, so the caller polls `game_continue` to see when the world opens.
pub fn load_career(experiment: Option<&str>) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    if let Some(experiment) = experiment {
        fields.insert("experiment".into(), json!(experiment));
        return request("load_experiment_save", fields);
    }
    request("load_last_save", fields)
}

/// Save the open career to its own file — the game's "Guardar", not "Guardar como".
///
/// This writes to the game and to disk: the plugin hands the running career to the game's save
/// module, which owns the file name and the compression. The reply says what was dispatched, not
/// that the bytes are on disk, because the write finishes after the call returns; `save_list`
/// sees the new file when it does.
pub fn save_game() -> Result<Value, ToolError> {
    request("save_game", Map::new())
}

/// The `send_event` bridge primitive (ADR 0011): dispatch event `event_id` with the single
/// reference of type `target` the screens have bound, carrying `value`.
///
/// This writes to the game. `value` is the plugin's generic value grammar: `null`, `{"int": n}`,
/// `{"record": {"<u32 key>": value, ...}}` or `{"person": "<identity>"}`; the meaning of every
/// key and event lives with the caller (see `lineup.rs`). The reply is the dispatch only, so the
/// caller reads the effect back.
pub fn send_event(event_id: u32, target: &str, value: Value) -> Result<Value, ToolError> {
    send_event_target(event_id, json!({ "bound": target }), value)
}

/// Like [`send_event`], with the target resolved by binding node path instead of reference type.
pub fn send_event_to_path(
    event_id: u32,
    target_path: &[String],
    value: Value,
) -> Result<Value, ToolError> {
    send_event_target(event_id, json!({ "path": target_path }), value)
}

fn send_event_target(event_id: u32, target: Value, value: Value) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("event_id".into(), json!(event_id));
    fields.insert("target".into(), target);
    fields.insert("value".into(), value);
    request("send_event", fields)
}

/// The read-only `binding_value` bridge primitive: resolve binding node names and report the
/// value's public type/kind and candidate count without dispatching or exposing identities.
pub fn binding_value(path: &[String]) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("path".into(), json!(path));
    request("binding_value", fields)
}

/// The `ui_find` bridge primitive (ADR 0011): the live UI elements that match `query` (`text`
/// contained, `name` or `type` equal, below `under`, at most `limit`), each with its `path`, its
/// ancestors' names and whether it is shown. Read-only.
pub fn ui_find(query: Map<String, Value>) -> Result<Value, ToolError> {
    request("ui_find", query)
}

/// The `ui_press` bridge primitive: press the game's own control for the element at `path`
/// through the control's API, never a pointer event. `expect`, when given, must be contained in
/// the element's text or name, so a stale path fails closed. `submit_event` lets an element with
/// no control take the controller's press instead. The reply is the dispatch only.
pub fn ui_press(path: &str, expect: Option<&str>, submit_event: bool) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("path".into(), json!(path));
    if let Some(expect) = expect {
        fields.insert("expect".into(), json!(expect));
    }
    fields.insert("submit_event".into(), json!(submit_event));
    request("ui_press", fields)
}

/// The `ui_press` bridge primitive with `toggle`: add the table row at `path` to, or drop it
/// from, its list's multi-selection, as a Ctrl+click does. Nothing but a table row is pressed.
pub fn ui_toggle_row(path: &str, expect: Option<&str>) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("path".into(), json!(path));
    if let Some(expect) = expect {
        fields.insert("expect".into(), json!(expect));
    }
    fields.insert("toggle".into(), json!(true));
    request("ui_press", fields)
}

/// The `ui_hover` bridge primitive: dispatch UI Toolkit hover events (`PointerEnterEvent`,
/// `PointerOverEvent`, `MouseEnterEvent`) on `path` and its enclosing menu item to open
/// hover-triggered submenus.
pub fn ui_hover(path: &str, expect: Option<&str>) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("path".into(), json!(path));
    if let Some(expect) = expect {
        fields.insert("expect".into(), json!(expect));
    }
    request("ui_hover", fields)
}

/// The `ui_pointer` bridge primitive: synthetic pointer events at the centre of an element's
/// world bound, for the few controls that answer only the pointer. `action` is `"click"` (a
/// press and release on `path`) or `"drag"` (press on `path`, `steps` moves, release on
/// `to_path`); each goes out as the UI Toolkit pointer event and its mouse twin. `click_event`
/// also sends a `ClickEvent` (off by default: one on an `SIButton` crashed the game natively).
/// The reply lists the events sent and the ones that threw, with the world bounds used. Unproven
/// live. Returns `Ok(None)` on an older bridge that predates `ui_pointer`, so callers can refuse
/// with a precise message (see [`ui_pointer_required`]).
pub fn ui_pointer(
    path: &str,
    expect: Option<&str>,
    action: &str,
    to_path: Option<&str>,
    steps: Option<u64>,
    click_event: bool,
) -> Result<Option<Value>, ToolError> {
    let mut fields = Map::new();
    fields.insert("path".into(), json!(path));
    if let Some(expect) = expect {
        fields.insert("expect".into(), json!(expect));
    }
    fields.insert("action".into(), json!(action));
    if let Some(to_path) = to_path {
        fields.insert("to_path".into(), json!(to_path));
    }
    if let Some(steps) = steps {
        fields.insert("steps".into(), json!(steps));
    }
    if click_event {
        fields.insert("click_event".into(), json!(true));
    }
    match request("ui_pointer", fields) {
        Ok(reply) => Ok(Some(reply)),
        Err(error)
            if error.code == Code::BackendError
                && error.message == "NotSupportedException: unknown op 'ui_pointer'" =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// [`ui_pointer`] for a caller with no other way: an older bridge is a refusal that says which
/// plugin to install, not a silent no-op.
pub fn ui_pointer_required(
    path: &str,
    expect: Option<&str>,
    action: &str,
    to_path: Option<&str>,
    steps: Option<u64>,
    click_event: bool,
) -> Result<Value, ToolError> {
    ui_pointer(path, expect, action, to_path, steps, click_event)?.ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the installed FmAgent.dll has no ui_pointer op, so nothing was clicked or dragged",
            "Build and install the current plugin (docs/developing.md), restart the game, and retry.",
        )
    })
}

/// A pointer click or drag spread over frames: `ui_pointer` steps (`down`, `move`… , `up`) sent
/// as separate requests, each answered after one Update tick, with no event target so the panel
/// routes each to the capturing element or the one under the point, as for a real mouse. The
/// game's drag manager resolves the drop target from the element under the pointer frame by
/// frame (live 2026-12-08: a one-frame drag left the source row marked `drag-over` and dropped
/// nothing). A drag moves `steps` times (default 6) to `to_path`'s centre and dwells there once
/// more before the release. Every step carries `gesture` and `steps`, ignored by the plugin, so
/// a log of the requests reads as one gesture. The reply lists the steps' replies; an older
/// plugin without steps is a refusal naming the plugin to install.
pub fn pointer_gesture(
    path: &str,
    expect: Option<&str>,
    gesture: &str,
    to_path: Option<&str>,
    steps: Option<u64>,
) -> Result<Value, ToolError> {
    let steps = steps.unwrap_or(6).clamp(1, 40);
    let step = |action: &str, fraction: Option<f64>, expect: Option<&str>| {
        let mut fields = Map::new();
        fields.insert("path".into(), json!(path));
        if let Some(expect) = expect {
            fields.insert("expect".into(), json!(expect));
        }
        fields.insert("action".into(), json!(action));
        fields.insert("gesture".into(), json!(gesture));
        if let Some(to_path) = to_path {
            fields.insert("to_path".into(), json!(to_path));
            fields.insert("fraction".into(), json!(fraction.unwrap_or(1.0)));
            fields.insert("steps".into(), json!(steps));
        }
        request("ui_pointer", fields).map_err(|error| {
            if error.code == Code::BackendError
                && (error.message.contains("unknown op 'ui_pointer'")
                    || error.message.contains("action is click or drag"))
            {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "the installed FmAgent.dll has no ui_pointer steps, so nothing was clicked or dragged",
                    "Build and install the current plugin (docs/developing.md), restart the game, and retry.",
                )
            } else {
                error
            }
        })
    };
    let mut sent = vec![step("down", Some(0.0), expect)?];
    if to_path.is_some() {
        for i in 1..=steps {
            sent.push(step("move", Some(i as f64 / steps as f64), None)?);
        }
        sent.push(step("move", Some(1.0), None)?);
    }
    sent.push(step("up", Some(1.0), None)?);
    Ok(json!({ "gesture": gesture, "path": path, "to_path": to_path, "steps": sent }))
}

/// The `ui_press` bridge primitive on a link: follow the `<link="n">` tag numbered `link` of the
/// text at `path`, as a click on the link's characters does (a person's name in a list).
pub fn ui_follow_link(path: &str, expect: Option<&str>, link: u64) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("path".into(), json!(path));
    if let Some(expect) = expect {
        fields.insert("expect".into(), json!(expect));
    }
    fields.insert("link".into(), json!(link));
    request("ui_press", fields)
}

/// The `ui_set_value` bridge primitive: set the text field, slider or toggle at `path`, or the
/// vertical offset of the scroll view there, through its own setter. The reply carries the value
/// the element holds afterwards.
pub fn ui_set_value(path: &str, value: Value) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("path".into(), json!(path));
    fields.insert("value".into(), value);
    request("ui_set_value", fields)
}

/// The `ui_bindings` bridge primitive (ADR 0011 / ADR 0012): inspect the live bound events
/// (`SIButton.Events`) and `BindingRoot` values for `paths`, and optionally the active screen's
/// built subtab action entries (`subtabs: true`). Returns `Ok(None)` on an older bridge that
/// predates `ui_bindings` so callers fall back cleanly (#93, #96).
pub fn ui_bindings(paths: &[String], subtabs: bool) -> Result<Option<Value>, ToolError> {
    let mut fields = Map::new();
    if !paths.is_empty() {
        fields.insert("paths".into(), json!(paths));
    }
    if subtabs {
        fields.insert("subtabs".into(), json!(true));
    }
    match request("ui_bindings", fields) {
        Ok(reply) => Ok(Some(reply)),
        Err(error)
            if error.code == Code::BackendError
                && error.message == "NotSupportedException: unknown op 'ui_bindings'" =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Read-only native Job Centre staff adverts query (`HumanJobCentreCreatedAdvertsCount`,
/// `HumanJobCentreCurrentAdvertsCount`, `HumanJobCentreCurrentAdverts` filtered to the managed
/// club). Returns `Ok(None)` on an older bridge that predates `staff_adverts_list` (#296).
pub fn staff_adverts_list() -> Result<Option<Value>, ToolError> {
    match request("staff_adverts_list", Map::new()) {
        Ok(reply) => Ok(Some(reply)),
        Err(error)
            if error.code == Code::BackendError
                && error.message == "NotSupportedException: unknown op 'staff_adverts_list'" =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Read-only NewGen classification op (#313): opens one property channel per named property on
/// each `FM.UI.PersonReference` the active screen binds. The property names and reply keys live
/// here (ADR 0011), not in the plugin.
pub fn newgen_flags(limit: u64) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert(
        "properties".into(),
        json!([
            { "property": "UniqueId", "key": "unique_id" },
            { "property": "Regenerated", "key": "is_newgen" },
            { "property": "IsPersonFemale", "key": "is_person_female" },
        ]),
    );
    fields.insert("limit".into(), json!(limit.clamp(1, 64)));
    request("newgen_flags", fields)
}

/// Read-only native work-permit / GBE query on the active `PlayerReport`'s uniquely bound
/// `FM.UI.PersonReference` (and nested `FM.UI.WorkPermitReference`, if exposed).
/// `Ok(None)` on an older bridge that predates `work_permit_read` (#164).
pub(crate) fn work_permit_read() -> Result<Option<Value>, ToolError> {
    match request("work_permit_read", Map::new()) {
        Ok(reply) => Ok(Some(reply)),
        Err(error)
            if error.code == Code::BackendError
                && error.message == "NotSupportedException: unknown op 'work_permit_read'" =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Synchronously query bound `SI.Core.Record`s in `SI.Bindable.Bindings.RootNode` via
/// `ui_bindings` (`filter` substring on binding path, `record_has` required property names)
/// (#96, ADR 0011 / ADR 0012). Returns `Ok(None)` on an older bridge that predates `ui_bindings`.
pub fn ui_bound_records(
    filter: Option<&str>,
    record_has: &[&str],
) -> Result<Option<Value>, ToolError> {
    ui_bound_records_limit(filter, record_has, None)
}

/// Like [`ui_bound_records`], with an optional upper bound on returned records (plugin clamps to 500).
pub fn ui_bound_records_limit(
    filter: Option<&str>,
    record_has: &[&str],
    limit: Option<u32>,
) -> Result<Option<Value>, ToolError> {
    let mut fields = Map::new();
    if let Some(f) = filter {
        fields.insert("filter".into(), json!(f));
    }
    if !record_has.is_empty() {
        fields.insert("record_has".into(), json!(record_has));
    }
    if let Some(n) = limit {
        fields.insert("limit".into(), json!(n));
    }
    match request("ui_bindings", fields) {
        Ok(reply) => Ok(Some(reply)),
        Err(error)
            if error.code == Code::BackendError
                && error.message == "NotSupportedException: unknown op 'ui_bindings'" =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The game's passive event log, one action per call: start, read or stop.
///
/// The three plugin ops are one surface because they share the same ring: `start` installs the
/// hooks and clears it, `read` drains it, `stop` unhooks and returns what was left. Nothing the
/// game does is altered — every hook returns and the game's call proceeds.
///
/// `start` may add three streams, all off unless asked for: `ui` (the screens' own events, where a
/// tab or menu press shows), `writes` (binding writes, where a dropdown or toggle shows) and
/// `contexts` (every event context a screen sends, with the element it was set up on, where a
/// dialog button or a tile shows). The other actions take no fields.
pub fn event_log(action: &str, ui: bool, writes: bool, contexts: bool) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    let op = match action {
        "start" => {
            for (name, on) in [("ui", ui), ("writes", writes), ("contexts", contexts)] {
                if on {
                    fields.insert(name.into(), json!(true));
                }
            }
            "event_log_start"
        }
        "stop" => "event_log_stop",
        _ => "event_log_read",
    };
    request(op, fields)
}

/// Write the tactic fields the schema names onto the live tactic, and verify by reading back.
///
/// Only `formation` and `mentality` are mapped to the game's own enum members; the other fields
/// go through so the plugin can refuse them with the reason instead of the client guessing.
pub fn tactics_set(
    formation: Option<&str>,
    mentality: Option<&str>,
    pressing_intensity: Option<&str>,
    passing_directness: Option<&str>,
    tempo: Option<&str>,
) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    if let Some(value) = formation {
        fields.insert("formation".into(), json!(value));
    }
    if let Some(value) = mentality {
        fields.insert("mentality".into(), json!(value));
    }
    if let Some(value) = pressing_intensity {
        fields.insert("pressing_intensity".into(), json!(value));
    }
    if let Some(value) = passing_directness {
        fields.insert("passing_directness".into(), json!(value));
    }
    if let Some(value) = tempo {
        fields.insert("tempo".into(), json!(value));
    }
    request("tactics_set", fields)
}

/// Open a game-world panel through the game's own `OpenPrimaryTabEvent`, or list the loaded ones.
///
/// With a `panel` that names one loaded `PanelID` asset exactly (or by numeric id) the plugin sends
/// the event; otherwise nothing is sent and the reply lists the loaded panels containing the text.
/// The reply is the dispatch: a screen's own read confirms what opened.
pub fn open_tab(panel: Option<&str>) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    if let Some(panel) = panel {
        fields.insert("panel".into(), json!(panel));
    }
    request("open_tab", fields)
}

/// Select a secondary tab using its panel identity. An older bridge or an unloaded asset
/// returns false, allowing the caller to navigate through its existing UI flow.
pub fn open_secondary_tab(
    panel: &str,
    asset_guid: &str,
    use_tab_object: bool,
) -> Result<bool, ToolError> {
    let op = if use_tab_object {
        "open_bound_secondary_tab"
    } else {
        "open_secondary_tab"
    };
    let fields = Map::from_iter([
        ("panel".into(), json!(panel)),
        ("asset_guid".into(), json!(asset_guid)),
    ]);
    match request(op, fields) {
        Ok(reply) => Ok(reply["dispatched"] == json!(true)),
        Err(error)
            if error.code == Code::BackendError
                && error.message == format!("NotSupportedException: unknown op '{op}'") =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// Select a secondary tab for an explicit entity `object_id` (e.g. a reserve/U21/U18 team ID or
/// competition ID discovered via `list_subtabs`). Returns the resolved `PanelID` name when
/// dispatched, or `Ok(None)` when the bridge did not dispatch or is an older plugin.
pub fn open_secondary_tab_for_object(
    panel: Option<&str>,
    asset_guid: &str,
    object_id: i64,
) -> Result<Option<String>, ToolError> {
    let mut fields = Map::from_iter([
        ("asset_guid".into(), json!(asset_guid)),
        ("object_id".into(), json!(object_id)),
    ]);
    if let Some(panel) = panel.map(str::trim).filter(|s| !s.is_empty()) {
        fields.insert("panel".into(), json!(panel));
    }
    match request("open_bound_secondary_tab", fields) {
        Ok(reply) if reply["dispatched"] == json!(true) => Ok(reply["panel"]
            .as_str()
            .map(str::to_string)
            .or_else(|| panel.map(str::to_string))),
        Ok(_) => Ok(None),
        Err(error)
            if error.code == Code::BackendError
                && error.message
                    == "NotSupportedException: unknown op 'open_bound_secondary_tab'" =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The persons the open screens have bound: one row per bindings record that carries a person,
/// with its identity, the node's path and the record's text and number entries. `filter` keeps
/// only paths containing that text. Read-only.
pub fn people(filter: Option<&str>) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    if let Some(filter) = filter {
        fields.insert("filter".into(), json!(filter));
    }
    request("squad_read", fields)
}

/// Read the player slots of the tactic the tactics screen has bound, through its property channels.
///
/// Read-only: the plugin opens one channel per slot-list property and reports what each delivered.
/// The reply counts the entries that carry a player reference, so `filled: null` with
/// `verified: false` means the slots were not readable on this build — not that the lineup is empty.
/// With no `TacticReference` bound the op fails closed instead of claiming zero filled.
pub fn lineup_read() -> Result<Value, ToolError> {
    request("lineup_read", Map::new())
}

/// The same, for a chosen row.
pub fn inbox_fields_at(index: i64) -> Result<Value, ToolError> {
    let mut fields = Map::new();
    fields.insert("index".into(), json!(index));
    request("inbox_fields", fields)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Mutex, MutexGuard};
    use std::thread::{JoinHandle, spawn};

    use super::*;

    /// The address is process-global state, so tests that set it take this lock in turn.
    static ENV: Mutex<()> = Mutex::new(());

    fn env_lock() -> MutexGuard<'static, ()> {
        ENV.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Points [`ADDR_ENV`] at one address for the life of the guard, with the lock held.
    pub(crate) struct BridgeEnv {
        _lock: MutexGuard<'static, ()>,
    }

    impl BridgeEnv {
        pub(crate) fn set(addr: &str) -> Self {
            let lock = env_lock();
            // SAFETY: the guard holds ENV, and no other test touches this variable meantime.
            unsafe { std::env::set_var(ADDR_ENV, addr) };
            Self { _lock: lock }
        }
    }

    impl Drop for BridgeEnv {
        fn drop(&mut self) {
            // SAFETY: as above; the lock is released only after this runs.
            unsafe { std::env::remove_var(ADDR_ENV) };
        }
    }

    /// One listener thread on a loopback port, answering exactly one connection with one line.
    pub(crate) struct TestServer {
        addr: String,
        requests: Receiver<String>,
        handle: Option<JoinHandle<()>>,
    }

    impl TestServer {
        /// Start a server that answers the request line with whatever `respond` returns.
        pub(crate) fn start(respond: impl FnOnce(&str) -> String + Send + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
            let addr = listener
                .local_addr()
                .expect("the bound address")
                .to_string();
            let (send, requests) = channel();
            let handle = spawn(move || {
                let Ok((stream, _)) = listener.accept() else {
                    return;
                };
                let mut request = String::new();
                if BufReader::new(&stream).read_line(&mut request).is_err() {
                    return;
                }
                let _ = send.send(request.clone());
                let reply = respond(request.trim_end());
                let _ = (&stream).write_all(format!("{reply}\n").as_bytes());
            });
            Self {
                addr,
                requests,
                handle: Some(handle),
            }
        }

        pub(crate) fn addr(&self) -> &str {
            &self.addr
        }

        /// The request line the client sent, once it arrives.
        pub(crate) fn request(&self) -> String {
            self.requests.recv().expect("the client sent a line")
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    /// A loopback server that answers every connection, one line each, through `respond`, for
    /// calls that make several bridge round trips. It is never joined: a test reads what it needs
    /// from [`ScriptedServer::requests`] and the thread ends with the process.
    pub(crate) struct ScriptedServer {
        addr: String,
        requests: Receiver<String>,
    }

    impl ScriptedServer {
        pub(crate) fn start(mut respond: impl FnMut(&str) -> String + Send + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
            let addr = listener
                .local_addr()
                .expect("the bound address")
                .to_string();
            let (send, requests) = channel();
            spawn(move || {
                for stream in listener.incoming() {
                    let Ok(stream) = stream else { return };
                    let mut request = String::new();
                    if BufReader::new(&stream).read_line(&mut request).is_err() {
                        return;
                    }
                    let reply = respond(request.trim_end());
                    if send.send(request.trim_end().to_string()).is_err() {
                        return;
                    }
                    let _ = (&stream).write_all(format!("{reply}\n").as_bytes());
                }
            });
            Self { addr, requests }
        }

        pub(crate) fn addr(&self) -> &str {
            &self.addr
        }

        /// Every request line received so far, decoded, in order.
        pub(crate) fn requests(&self) -> Vec<Value> {
            self.requests
                .try_iter()
                .map(|line| serde_json::from_str(&line).expect("the request is JSON"))
                .collect()
        }
    }

    /// The id of a request line, so a reply can echo it.
    pub(crate) fn id_of(line: &str) -> i64 {
        let request: Value = serde_json::from_str(line).expect("the request is JSON");
        request["id"]
            .as_i64()
            .expect("the request has an integer id")
    }

    #[test]
    fn a_late_inbox_is_read_again_and_reported_after_the_last_try() {
        let late = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(2));
        let left = late.clone();
        let server = ScriptedServer::start(move |line| {
            if left.load(Ordering::SeqCst) > 0 {
                left.fetch_sub(1, Ordering::SeqCst);
                return format!(
                    r#"{{"id":{},"ok":false,"error":"TimeoutException: the complete inbox was not delivered by the game"}}"#,
                    id_of(line)
                );
            }
            format!(
                r#"{{"id":{},"ok":true,"result":{{"messages":[]}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        assert_eq!(
            inbox_list(false, false).expect("the third read"),
            json!({"messages": []})
        );
        assert_eq!(server.requests().len(), 3);

        late.store(10, Ordering::SeqCst);
        let error = inbox_list(false, false).expect_err("every read was late");
        assert!(inbox_late(&error), "{}", error.message);
        assert!(error.message.ends_with("(4 reads)"), "{}", error.message);
        assert_eq!(server.requests().len(), 4);
    }

    #[test]
    fn a_late_response_is_not_sent_again() {
        let server = ScriptedServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":false,"error":"the game did not finish the request in time"}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        let error = inbox_respond(0, 0, true, true).expect_err("the response was late");
        assert!(inbox_late(&error));
        assert_eq!(server.requests().len(), 1);
    }

    #[test]
    fn a_late_read_is_retryable_and_a_late_write_is_not() {
        let read = timed_out("127.0.0.1:1", "ui_find");
        assert!(read.retryable);
        let write = timed_out("127.0.0.1:1", "ui_press");
        assert!(!write.retryable);
        assert_eq!(write.code, Code::Timeout);
        assert!(
            write.message.contains("may already have run"),
            "{}",
            write.message
        );
    }
    #[test]
    fn discovery_read_ops_are_retryable_on_timeout() {
        for op in ["dump_ui", "list_subtabs", "bound_reference_fields"] {
            let read = timed_out(DEFAULT_ADDR, op);
            assert!(read.retryable, "{op} should be retryable");
        }
    }

    #[test]
    fn dump_ui_with_forwards_and_clamps_optional_fields() {
        let server = ScriptedServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"documents":[],"nodes":0,"truncated":false}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());

        dump_ui().expect("default dump_ui");
        dump_ui_with(Some("  TacticsPanel "), Some(99), Some(50)).expect("clamped dump_ui");
        dump_ui_with(Some("  "), Some(0), Some(99999)).expect("blank under + other clamps");

        let requests = server.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0]["op"], "dump_ui");
        assert!(requests[0].get("under").is_none());
        assert!(requests[0].get("max_depth").is_none());
        assert!(requests[0].get("max_nodes").is_none());

        assert_eq!(requests[1]["op"], "dump_ui");
        assert_eq!(requests[1]["under"], "TacticsPanel");
        assert_eq!(requests[1]["max_depth"], 32);
        assert_eq!(requests[1]["max_nodes"], 100);

        assert_eq!(requests[2]["op"], "dump_ui");
        assert!(requests[2].get("under").is_none());
        assert_eq!(requests[2]["max_depth"], 1);
        assert_eq!(requests[2]["max_nodes"], 10000);
    }

    #[test]
    fn list_subtabs_forwards_options_and_detects_older_plugin() {
        {
            let server = TestServer::start(|line| {
                format!(
                    r#"{{"id":{},"ok":true,"result":{{"scope":"main_tabs","main_tabs":[]}}}}"#,
                    id_of(line)
                )
            });
            let _env = BridgeEnv::set(server.addr());
            let reply = list_subtabs(Some(" main_tabs "), Some(" tactics "), Some(5000))
                .unwrap()
                .expect("list_subtabs reply");
            assert_eq!(reply["scope"], "main_tabs");
            let request: Value = serde_json::from_str(&server.request()).unwrap();
            assert_eq!(request["op"], "list_subtabs");
            assert_eq!(request["scope"], "main_tabs");
            assert_eq!(request["filter"], "tactics");
            assert_eq!(request["limit"], 2000);
        }

        {
            let old = TestServer::start(|line| {
                json!({
                    "id": id_of(line),
                    "ok": false,
                    "error": "NotSupportedException: unknown op 'list_subtabs'",
                })
                .to_string()
            });
            let _env = BridgeEnv::set(old.addr());
            assert!(list_subtabs(None, None, None).unwrap().is_none());
        }
    }

    #[test]
    fn bound_reference_fields_forwards_options_and_detects_older_plugin() {
        {
            let server = TestServer::start(|line| {
                format!(
                    r#"{{"id":{},"ok":true,"result":{{"types":[],"type_count":0}}}}"#,
                    id_of(line)
                )
            });
            let _env = BridgeEnv::set(server.addr());
            let reply = bound_reference_fields(Some(" Tactic "), Some(" 0/1/2 "), Some(0))
                .unwrap()
                .expect("bound_reference_fields reply");
            assert_eq!(reply["type_count"], 0);
            let request: Value = serde_json::from_str(&server.request()).unwrap();
            assert_eq!(request["op"], "bound_reference_fields");
            assert_eq!(request["type"], "Tactic");
            assert_eq!(request["under"], "0/1/2");
            assert_eq!(request["limit"], 1);
        }

        {
            let old = TestServer::start(|line| {
                json!({
                    "id": id_of(line),
                    "ok": false,
                    "error": "NotSupportedException: unknown op 'bound_reference_fields'",
                })
                .to_string()
            });
            let _env = BridgeEnv::set(old.addr());
            assert!(bound_reference_fields(None, None, None).unwrap().is_none());
        }
    }

    #[test]
    fn a_successful_round_trip_returns_the_result() {
        let server = TestServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"state":"loaded","frame":42}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        let result = request("ping", Map::new()).expect("a successful reply");
        assert_eq!(result, json!({"state": "loaded", "frame": 42}));
    }

    #[test]
    fn a_failed_reply_is_the_servers_error() {
        let server = TestServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":false,"error":"the UI tree is not ready"}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        let error = dump_ui().unwrap_err();
        assert_eq!(error.message, "the UI tree is not ready");
        assert_eq!(error.code, Code::BackendError);
        assert_eq!(error.details.as_deref(), Some(&json!({"op": "dump_ui"})));
    }

    #[test]
    fn a_missing_listener_names_the_address_and_does_not_panic() {
        // Binding and releasing a port leaves a loopback address that refuses connections.
        let closed = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
        let addr = closed.local_addr().expect("the bound address").to_string();
        drop(closed);
        let _env = BridgeEnv::set(&addr);
        let error = ping().unwrap_err();
        assert!(error.message.contains(&addr), "{error}");
        assert_eq!(error.code, Code::BackendUnavailable);
        assert!(error.retryable);
        assert!(error.next_step.contains("game_launch"), "{error}");
    }

    #[test]
    fn ping_sends_the_op_and_an_integer_id() {
        let server = TestServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"alive":true}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        ping().expect("a reply");
        let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
        assert_eq!(request["op"], json!("ping"));
        assert!(request["id"].is_i64(), "{request}");
    }

    #[test]
    fn secondary_tab_reports_whether_the_game_dispatched_it() {
        for (result, expected) in [
            (
                json!({"ok": true, "result": {"dispatched": true}}),
                Some(true),
            ),
            (
                json!({"ok": true, "result": {"dispatched": false}}),
                Some(false),
            ),
            (
                json!({"ok": false, "error": "NotSupportedException: unknown op 'open_secondary_tab'"}),
                Some(false),
            ),
            (
                json!({"ok": false, "error": "the game did not run the request in time"}),
                None,
            ),
        ] {
            let server = TestServer::start(move |line| {
                let mut reply = result;
                reply["id"] = json!(id_of(line));
                reply.to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let actual =
                open_secondary_tab("GoOnHolidayCard", "7ee51df42b0a89646a12ba40c2446ee5", false);
            match expected {
                Some(dispatched) => assert_eq!(actual.unwrap(), dispatched),
                None => assert_eq!(actual.unwrap_err().code, Code::BackendError),
            }
            let request: Value = serde_json::from_str(&server.request()).unwrap();
            assert_eq!(request["op"], "open_secondary_tab");
            assert_eq!(request["panel"], "GoOnHolidayCard");
            assert_eq!(request["asset_guid"], "7ee51df42b0a89646a12ba40c2446ee5");
        }
    }

    #[test]
    fn manager_panels_require_a_bridge_that_resolves_the_bound_object() {
        let server = TestServer::start(|line| {
            json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'open_bound_secondary_tab'",
            })
            .to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let asset = "00f51e1cd2f1bfd46806c90cabb6da7f";
        assert!(!open_secondary_tab("MyCareerMyContractCard", asset, true).unwrap());
        let request: Value = serde_json::from_str(&server.request()).unwrap();
        assert_eq!(request["op"], "open_bound_secondary_tab");
        assert_eq!(request["panel"], "MyCareerMyContractCard");
        assert_eq!(request["asset_guid"], asset);
    }

    #[test]
    fn ui_pointer_sends_its_fields() {
        let server = TestServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"sent":["PointerDownEvent"]}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = ui_pointer("0/1", Some("2"), "drag", Some("0/2"), Some(4), true)
            .unwrap()
            .expect("a reply");
        assert_eq!(reply["sent"], json!(["PointerDownEvent"]));
        let request: Value = serde_json::from_str(&server.request()).unwrap();
        assert_eq!(request["op"], "ui_pointer");
        assert_eq!(request["path"], "0/1");
        assert_eq!(request["expect"], "2");
        assert_eq!(request["action"], "drag");
        assert_eq!(request["to_path"], "0/2");
        assert_eq!(request["steps"], 4);
        assert_eq!(request["click_event"], true);
    }

    #[test]
    fn ui_pointer_tells_an_older_plugin_apart() {
        let old = ScriptedServer::start(|line| {
            json!({"id": id_of(line), "ok": false,
                "error": "NotSupportedException: unknown op 'ui_pointer'"})
            .to_string()
        });
        let _env = BridgeEnv::set(old.addr());
        assert!(
            ui_pointer("0/1", None, "click", None, None, false)
                .unwrap()
                .is_none()
        );
        let refused = ui_pointer_required("0/1", None, "click", None, None, false).unwrap_err();
        assert_eq!(refused.code, Code::PreconditionFailed);
        assert!(
            refused.message.contains("ui_pointer"),
            "{}",
            refused.message
        );
        let request = &old.requests()[0];
        assert!(request.get("click_event").is_none() && request.get("to_path").is_none());
    }

    #[test]
    fn the_inbox_ops_keep_their_names() {
        for (op, call) in [
            (
                "inbox_list",
                (|| inbox_list(true, true)) as fn() -> Result<Value, ToolError>,
            ),
            (
                "inbox_fields",
                inbox_fields as fn() -> Result<Value, ToolError>,
            ),
            (
                "inbox_options",
                (|| inbox_options(0, true)) as fn() -> Result<Value, ToolError>,
            ),
            (
                "inbox_respond",
                (|| inbox_respond(0, 0, true, false)) as fn() -> Result<Value, ToolError>,
            ),
            (
                "continue_game",
                (|| continue_game(1, true)) as fn() -> Result<Value, ToolError>,
            ),
            (
                "reference_fields",
                (|| reference_fields("BoardRequestReference")) as fn() -> Result<Value, ToolError>,
            ),
            (
                "board_requests",
                board_requests as fn() -> Result<Value, ToolError>,
            ),
            (
                "club_values",
                (|| club_values(&["ActiveBoardRequestsCount".to_string()]))
                    as fn() -> Result<Value, ToolError>,
            ),
            (
                "load_last_save",
                (|| load_career(None)) as fn() -> Result<Value, ToolError>,
            ),
            (
                "tactics_set",
                (|| tactics_set(Some("4-3-3"), Some("positive"), None, None, None))
                    as fn() -> Result<Value, ToolError>,
            ),
            (
                "send_event",
                (|| send_event(43, "FM.UI.TeamTacticReference", Value::Null))
                    as fn() -> Result<Value, ToolError>,
            ),
            ("game_state", game_state as fn() -> Result<Value, ToolError>),
            (
                "ui_find",
                (|| ui_find(Map::new())) as fn() -> Result<Value, ToolError>,
            ),
            (
                "ui_press",
                (|| ui_press("0/1", None, false)) as fn() -> Result<Value, ToolError>,
            ),
            (
                "ui_set_value",
                (|| ui_set_value("0/1", json!("text"))) as fn() -> Result<Value, ToolError>,
            ),
            (
                "ui_pointer",
                (|| ui_pointer_required("0/1", None, "click", None, None, false))
                    as fn() -> Result<Value, ToolError>,
            ),
            (
                "open_tab",
                (|| open_tab(None)) as fn() -> Result<Value, ToolError>,
            ),
            (
                "lineup_read",
                lineup_read as fn() -> Result<Value, ToolError>,
            ),
            (
                "squad_read",
                (|| people(None)) as fn() -> Result<Value, ToolError>,
            ),
        ] {
            let server = TestServer::start(|line| {
                format!(r#"{{"id":{},"ok":true,"result":{{}}}}"#, id_of(line))
            });
            let _env = BridgeEnv::set(server.addr());
            call().expect("a reply");
            let request: Value =
                serde_json::from_str(&server.request()).expect("the request is JSON");
            assert_eq!(request["op"], json!(op));
        }
    }

    #[test]
    fn open_secondary_tab_for_object_sends_object_id_and_returns_panel() {
        let asset = "7957386accba7b44d81ac248d04efbac";
        let server = TestServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"dispatched":true,"panel":"TeamSquadReport","object_id":2000778596}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        let panel = open_secondary_tab_for_object(None, asset, 2000778596).unwrap();
        assert_eq!(panel.as_deref(), Some("TeamSquadReport"));
        let request: Value = serde_json::from_str(&server.request()).unwrap();
        assert_eq!(request["op"], json!("open_bound_secondary_tab"));
        assert_eq!(request["asset_guid"], json!(asset));
        assert_eq!(request["object_id"], json!(2000778596));
        assert!(request.get("panel").is_none());
    }
}
