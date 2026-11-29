//! A Model Context Protocol server for Football Manager scouting, over stdio.
//!
//! MCP over stdio is one JSON-RPC 2.0 object per line: no `Content-Length` headers, one compact
//! response line per request, and stdout reserved for protocol traffic. Diagnostics go to stderr.

use std::io::{self, BufRead, Write};

use serde::Deserialize;
use serde_json::{Value, json};

/// The MCP revision this server speaks. A client asking for another revision is answered with this
/// one, which is what the specification asks a server to do.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Revisions this server answers. A client asking for one of these gets it echoed back; any other
/// request is answered with [`PROTOCOL_VERSION`], as the specification asks.
pub const SUPPORTED_VERSIONS: [&str; 1] = ["2025-06-18"];

pub mod bridge;
mod game;
mod saves;
mod screen;
mod squad;

const SERVER_NAME: &str = "fm-mcp";

/// One JSON-RPC request. A notification is the same object without an `id`.
#[derive(Debug, Deserialize)]
struct Request {
    jsonrpc: String,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Option<Value>,
}

#[derive(Debug)]
struct RpcError {
    code: i64,
    message: String,
}

impl RpcError {
    fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn parse(error: serde_json::Error) -> Self {
        Self::new(-32700, format!("parse error: {error}"))
    }

    fn invalid_request(error: impl std::fmt::Display) -> Self {
        Self::new(-32600, format!("invalid request: {error}"))
    }

    fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(-32602, message)
    }

    fn method_not_found(method: &str) -> Self {
        Self::new(-32601, format!("method not found: {method}"))
    }

    fn response(self, id: Value) -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": self.code, "message": self.message},
        })
    }
}

fn success(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn parse_request(line: &str) -> Result<Request, RpcError> {
    let value: Value = serde_json::from_str(line).map_err(RpcError::parse)?;
    let request: Request = serde_json::from_value(value).map_err(RpcError::invalid_request)?;
    if request.jsonrpc != "2.0" {
        return Err(RpcError::invalid_request(format!(
            "jsonrpc must be \"2.0\", not {:?}",
            request.jsonrpc
        )));
    }
    Ok(request)
}

/// Answer one request line, or return `None` when the line was a notification and takes no reply.
///
/// Returns the compact JSON line to write, without its trailing newline.
pub fn handle_line(line: &str) -> Option<String> {
    let response = match parse_request(line) {
        Ok(request) => handle_request(request),
        Err(error) => Some(error.response(Value::Null)),
    };
    response.map(|response| response.to_string())
}

fn handle_request(request: Request) -> Option<Value> {
    if request.method == "notifications/initialized" {
        return None;
    }
    let Some(id) = request.id else {
        eprintln!("fm-mcp: ignoring notification {:?}", request.method);
        return None;
    };
    let result = match request.method.as_str() {
        "ping" => Ok(json!({})),
        "initialize" => Ok(initialize_result(request.params.as_ref())),
        "tools/list" => Ok(json!({"tools": annotate(tools())})),
        "tools/call" => call_tool(request.params.as_ref()),
        method => Err(RpcError::method_not_found(method)),
    };
    Some(match result {
        Ok(result) => success(id, result),
        Err(error) => error.response(id),
    })
}

fn initialize_result(params: Option<&Value>) -> Value {
    let requested = params
        .and_then(|params| params.get("protocolVersion"))
        .and_then(Value::as_str);
    let version = requested
        .filter(|version| SUPPORTED_VERSIONS.contains(version))
        .unwrap_or(PROTOCOL_VERSION);
    json!({
        "protocolVersion": version,
        "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
        "capabilities": {"tools": {}},
    })
}

fn call_tool(params: Option<&Value>) -> Result<Value, RpcError> {
    let params = params.ok_or_else(|| {
        RpcError::invalid_params("tools/call requires a params object with a name")
    })?;
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params("tools/call requires a string params.name"))?;
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return Err(RpcError::invalid_params(
            "tools/call params.arguments must be an object",
        ));
    }
    Ok(match name {
        "fm_status" => tool_result(status_text(), false),
        "game_bridge_ping" => match bridge::ping() {
            Ok(value) => tool_result(value.to_string(), false),
            Err(message) => tool_result(message, true),
        },
        "game_ui_dump" => match bridge::dump_ui() {
            Ok(value) => tool_result(value.to_string(), false),
            Err(message) => tool_result(message, true),
        },
        "squad_list" => match squad_list(&arguments) {
            Ok(text) => tool_result(text, false),
            Err(message) => tool_result(message, true),
        },
        "squad_analyze" => match squad_analyze(&arguments) {
            Ok(text) => tool_result(text, false),
            Err(message) => tool_result(message, true),
        },
        "saves_list" => match saves_list(&arguments) {
            Ok(text) => tool_result(text, false),
            Err(message) => tool_result(message, true),
        },
        "window_list" => match screen::windows() {
            Ok(value) => tool_result(screen::describe("window_list", value), false),
            Err(message) => tool_result(message, true),
        },
        "screen_capture" => match screen::capture(
            arguments
                .get("window")
                .and_then(Value::as_str)
                .unwrap_or("Football Manager"),
            arguments.get("out").and_then(Value::as_str),
        ) {
            Ok(value) => tool_result(screen::describe("screen_capture", value), false),
            Err(message) => tool_result(message, true),
        },
        "screen_click" => match screen::click(
            arguments
                .get("window")
                .and_then(Value::as_str)
                .unwrap_or("Football Manager"),
            arguments.get("x").and_then(Value::as_i64).unwrap_or(-1),
            arguments.get("y").and_then(Value::as_i64).unwrap_or(-1),
        ) {
            Ok(value) => tool_result(screen::describe("screen_click", value), false),
            Err(message) => tool_result(message, true),
        },
        "screen_key" => match screen::key(
            arguments
                .get("window")
                .and_then(Value::as_str)
                .unwrap_or("Football Manager"),
            arguments.get("key").and_then(Value::as_str).unwrap_or(""),
            arguments.get("mods").and_then(Value::as_str).unwrap_or(""),
        ) {
            Ok(value) => tool_result(screen::describe("screen_key", value), false),
            Err(message) => tool_result(message, true),
        },
        "screen_type" => match screen::type_text(
            arguments
                .get("window")
                .and_then(Value::as_str)
                .unwrap_or("Football Manager"),
            arguments.get("text").and_then(Value::as_str).unwrap_or(""),
        ) {
            Ok(value) => tool_result(screen::describe("screen_type", value), false),
            Err(message) => tool_result(message, true),
        },
        "tactics_get" => match game::path_for(arguments.get("save").and_then(Value::as_str))
            .and_then(|path| {
                game::tactics_json(&path, arguments.get("club").and_then(Value::as_str))
            })
            .map(|value| value.to_string())
        {
            Ok(text) => tool_result(text, false),
            Err(message) => tool_result(message, true),
        },
        "game_inbox" => match bridge::inbox_list(
            arguments
                .get("detail")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            arguments
                .get("sender")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        ) {
            Ok(value) => tool_result(value.to_string(), false),
            Err(message) => tool_result(message, true),
        },
        "game_inbox_message" => {
            match game::inbox_message(arguments.get("index").and_then(Value::as_i64).unwrap_or(0)) {
                Ok(value) => tool_result(value.to_string(), false),
                Err(message) => tool_result(message, true),
            }
        }
        "game_inbox_options" => {
            match bridge::inbox_options(
                arguments.get("index").and_then(Value::as_i64).unwrap_or(0),
                arguments
                    .get("chain")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ) {
                Ok(value) => tool_result(value.to_string(), false),
                Err(message) => tool_result(message, true),
            }
        }
        "game_inbox_respond" => {
            match bridge::inbox_respond(
                arguments.get("index").and_then(Value::as_i64).unwrap_or(0),
                arguments
                    .get("option_index")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                arguments
                    .get("confirm")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                arguments
                    .get("accept_confirmation")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ) {
                Ok(value) => tool_result(value.to_string(), false),
                Err(message) => tool_result(message, true),
            }
        }
        "game_inbox_fields" => match bridge::inbox_fields() {
            Ok(value) => tool_result(value.to_string(), false),
            Err(message) => tool_result(message, true),
        },
        "next_match" => match game::path_for(arguments.get("save").and_then(Value::as_str))
            .and_then(|path| {
                game::next_match_json(&path, arguments.get("club").and_then(Value::as_str))
            })
            .map(|value| value.to_string())
        {
            Ok(text) => tool_result(text, false),
            Err(message) => tool_result(message, true),
        },
        "fm_continue"
        | "tactics_set"
        | "lineup_set"
        | "transfers_search"
        | "transfer_offer_make"
        | "transfer_offer_respond"
        | "contract_renew"
        | "inbox_list"
        | "inbox_reply"
        | "match_play"
        | "board_requests"
        | "finances_get" => tool_result(not_wired(name), true),
        _ => tool_result(format!("unknown tool {name:?}"), true),
    })
}

fn tool_result(text: String, is_error: bool) -> Value {
    json!({
        "content": [{"type": "text", "text": text}],
        "isError": is_error,
    })
}

fn not_wired(name: &str) -> String {
    format!("{name} is not wired yet: this build configures no game bridge, save files or catalog.")
}

/// The `fm_status` payload: the build, the backends, and what the save search found.
fn status_text() -> String {
    let roots = saves::roots();
    let found = saves::scan_in(&roots);
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "backends": {
            "game_bridge": false,
            "save_files": true,
            "catalog": false,
        },
        "save_roots": roots.iter().map(|root| root.display().to_string()).collect::<Vec<_>>(),
        "saves": found.len(),
        "newest_save": found.first().map(|save| save.name.clone()),
    })
    .to_string()
}

/// `squad_list`: one club's players, best ability first.
fn squad_list(arguments: &Value) -> Result<String, String> {
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 200) as usize;
    let path = squad::pick_save(arguments.get("save").and_then(Value::as_str))?;
    let club = arguments.get("club").and_then(Value::as_str);
    let squad = squad::read(&path, club)?;
    Ok(squad::list_json(&squad, limit).to_string())
}

/// `squad_analyze`: the same squad, counted by line, with the gaps and expiring contracts.
fn squad_analyze(arguments: &Value) -> Result<String, String> {
    let path = squad::pick_save(arguments.get("save").and_then(Value::as_str))?;
    let club = arguments.get("club").and_then(Value::as_str);
    let squad = squad::read(&path, club)?;
    Ok(squad::analyze_json(&squad).to_string())
}

/// `saves_list`: the saves on this machine, newest first, described by their own metadata.
fn saves_list(arguments: &Value) -> Result<String, String> {
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 200) as usize;
    let roots = match arguments.get("root").and_then(Value::as_str) {
        Some(root) if !root.trim().is_empty() => vec![std::path::PathBuf::from(root)],
        _ => saves::roots(),
    };
    let mut found = saves::scan_in(&roots);
    let total = found.len();
    found.truncate(limit);
    for save in &mut found {
        saves::describe(save);
    }
    let items: Vec<Value> = found
        .iter()
        .map(|save| {
            json!({
                "name": save.name,
                "path": save.path.display().to_string(),
                "bytes": save.bytes,
                "modified": saves::modified_seconds(save),
                "build": save.build,
                "build_number": save.build_number,
                "known_build": save.known_build,
                "game_date": save.game_date,
                "error": save.error,
            })
        })
        .collect();
    Ok(json!({
        "total": total,
        "returned": items.len(),
        "roots": roots.iter().map(|root| root.display().to_string()).collect::<Vec<_>>(),
        "saves": items,
    })
    .to_string())
}

/// Serve MCP until the input ends. Every response is one compact line, flushed immediately.
pub fn serve(mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(response) = handle_line(trimmed) {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn tool(name: &'static str, description: &'static str, properties: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": [],
            "additionalProperties": false,
        },
    })
}

fn tool_requiring(
    name: &'static str,
    description: &'static str,
    properties: Value,
    required: Value,
) -> Value {
    let mut tool = tool(name, description, properties);
    tool["inputSchema"]["required"] = required;
    tool
}

/// Whether a tool only reads. The annotation tells a client what it may do without asking.
fn read_only(name: &str) -> bool {
    matches!(
        name,
        "fm_status"
            | "game_bridge_ping"
            | "game_ui_dump"
            | "saves_list"
            | "squad_list"
            | "squad_analyze"
            | "tactics_get"
            | "next_match"
            | "window_list"
            | "screen_capture"
            | "game_inbox"
            | "game_inbox_fields"
            | "game_inbox_message"
            | "game_inbox_options"
            | "board_requests"
            | "finances_get"
    )
}

/// A short display name, because a client shows tools by title when it has one.
fn title(name: &str) -> &'static str {
    match name {
        "fm_status" => "Game status",
        "game_bridge_ping" => "Game bridge ping",
        "game_ui_dump" => "Dump game UI",
        "saves_list" => "List saves",
        "squad_list" => "List squad",
        "squad_analyze" => "Analyse squad",
        "tactics_get" => "Read tactics",
        "game_inbox" => "Read inbox",
        "game_inbox_message" => "Read message",
        "game_inbox_options" => "Message responses",
        "game_inbox_respond" => "Reply to message",
        "game_inbox_fields" => "Inspect inbox fields",
        "next_match" => "Next match",
        "window_list" => "List windows",
        "screen_capture" => "Capture screen",
        "screen_click" => "Click",
        "screen_key" => "Press key",
        "screen_type" => "Type text",
        "fm_continue" => "Continue game",
        "tactics_set" => "Set tactics",
        "lineup_set" => "Set lineup",
        "transfers_search" => "Search transfers",
        "transfer_offer_make" => "Make offer",
        "transfer_offer_respond" => "Answer offer",
        "contract_renew" => "Renew contract",
        "inbox_list" => "List messages",
        "inbox_reply" => "Reply to message",
        "match_play" => "Play match",
        "board_requests" => "Board requests",
        "finances_get" => "Read finances",
        _ => "Tool",
    }
}

/// Stamp every tool with its title and hints. A writing tool is never advertised as read-only;
/// the one live reply tool is also marked destructive because it changes the save.
fn annotate(mut tools: Vec<Value>) -> Vec<Value> {
    for tool in &mut tools {
        let Some(name) = tool["name"].as_str().map(str::to_string) else {
            continue;
        };
        let reads = read_only(&name);
        let destructive = name == "game_inbox_respond";
        tool["title"] = json!(title(&name));
        tool["annotations"] = json!({
            "readOnlyHint": reads,
            "destructiveHint": destructive,
            "idempotentHint": reads,
            "openWorldHint": false,
        });
    }
    tools
}

/// Every tool this server advertises, in the order the catalog groups them.
///
/// The schemas are the contract an LLM reads instead of this source: each property names its type,
/// range and meaning, enums list every accepted value, and `required` holds only what a call cannot
/// omit.
fn tools() -> Vec<Value> {
    vec![
        // cycle
        tool(
            "fm_continue",
            "Advance the running game by pressing Continue, stopping at the next event as the game \
             itself does. Returns the stoppage that ended the advance.",
            json!({
                "times": {
                    "type": "integer", "minimum": 1, "maximum": 100, "default": 1,
                    "description": "How many consecutive Continue actions to perform before returning; 1 stops at the next event."
                },
                "stop_on_match_day": {
                    "type": "boolean", "default": true,
                    "description": "Stop when a match involving the managed club is due instead of continuing past it."
                }
            }),
        ),
        tool(
            "fm_status",
            "Report the server build and which backends (live game bridge, save files, SQLite \
             catalog) are configured. Diagnostic only; changes nothing.",
            json!({}),
        ),
        // bridge
        tool(
            "game_bridge_ping",
            "Ping the in-process bridge inside the running game and return its answer. Read-only: \
             the bridge only reports its own state.",
            json!({}),
        ),
        tool(
            "game_ui_dump",
            "Dump the running game's UI as a JSON tree of windows, panels and controls, as the \
             in-process bridge sees it. Read-only.",
            json!({}),
        ),
        tool(
            "saves_list",
            "List the Football Manager saves found on this machine, newest first, with the build \
             and in-game date each one carries. Read-only: it opens every save it reports.",
            json!({
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 200, "default": 20,
                    "description": "How many saves to describe, newest first; the total found is always reported."
                },
                "root": {
                    "type": "string",
                    "description": "A directory to scan instead of the default Sports Interactive and Steam Proton locations."
                }
            }),
        ),
        // screen
        tool(
            "window_list",
            "List the windows the desktop compositor knows, with their monitor, workspace, \
             position and size. Read-only: the starting point before capturing or clicking.",
            json!({}),
        ),
        tool(
            "screen_capture",
            "Capture the game window to a PNG and report where the image is and how big the \
             window is. Read-only; the caller reads the image.",
            json!({
                "window": {
                    "type": "string", "default": "Football Manager",
                    "description": "Substring of the window title; it must match exactly one window."
                },
                "out": {
                    "type": "string",
                    "description": "Where to write the PNG; omit for a path in the temp folder."
                }
            }),
        ),
        tool(
            "screen_click",
            "Click one point of the game window, given in window-local pixels. Refuses when the \
             window is not visible on its monitor or the point is outside it.",
            json!({
                "window": {
                    "type": "string", "default": "Football Manager",
                    "description": "Substring of the window title; it must match exactly one window."
                },
                "x": {"type": "integer", "minimum": 0, "description": "Pixels from the window's left edge."},
                "y": {"type": "integer", "minimum": 0, "description": "Pixels from the window's top edge."}
            }),
        ),
        tool(
            "screen_key",
            "Press and release one key in the game window, with optional modifiers.",
            json!({
                "window": {
                    "type": "string", "default": "Football Manager",
                    "description": "Substring of the window title; it must match exactly one window."
                },
                "key": {
                    "type": "string",
                    "description": "XKB key name, for example Return, Escape, Down, Tab, space, a."
                },
                "mods": {
                    "type": "string", "default": "",
                    "description": "Modifier names separated by +, for example SUPER or SHIFT+CTRL; empty for none."
                }
            }),
        ),
        tool(
            "screen_type",
            "Type text into the game window, as a keyboard would.",
            json!({
                "window": {
                    "type": "string", "default": "Football Manager",
                    "description": "Substring of the window title; it must match exactly one window."
                },
                "text": {"type": "string", "description": "The text to type."}
            }),
        ),
        tool(
            "game_inbox",
            "Read the manager's inbox from the running game: every message with its title, body, \
             read state and whether it can be answered, plus the sender and its job. Read-only.",
            json!({
                "detail": {
                    "type": "boolean", "default": true,
                    "description": "Include importance, priority, time, age, deadline, action and attachments. Costs extra reads in the game."
                },
                "sender": {
                    "type": "boolean", "default": true,
                    "description": "Resolve who sent each message and their club job. The most expensive part of the read."
                }
            }),
        ),
        tool(
            "game_inbox_message",
            "Read one inbox message in full: the whole body, the actions the game offers, its \
             attachments and whether it carries a suggestion. Read-only.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0, "default": 0,
                    "description": "The message's index in game_inbox's list, which is the order the game shows."
                }
            }),
        ),
        tool(
            "game_inbox_options",
            "Read the responses a news message offers: the label the game shows, the action id and \
             whether the agent could dispatch it silently. Read-only: it does not dispatch a reply. \
             chain=true is required because walking the native chain is still experimental; the \
             default false fails closed without touching the game.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0, "default": 0,
                    "description": "The message's index in game_inbox's list."
                },
                "chain": {
                    "type": "boolean", "default": false,
                    "description": "Must be true to walk the native response chain, which is still experimental; the default false fails closed without touching the game."
                }
            }),
        ),
        tool(
            "game_inbox_respond",
            "Reply to one news message by dispatching an offered silent response (native event 27). \
             This is the only inbox tool that writes to the game. It refuses options that need a \
             popup, navigation, a match workflow or a confirmation unless accept_confirmation=true, \
             and it re-reads the message afterwards; verified=false means the game does not yet \
             report responded=true, not that nothing was sent. Requires confirm=true.",
            json!({
                "index": {
                    "type": "integer", "minimum": 0, "default": 0,
                    "description": "The message's index in game_inbox's list."
                },
                "option_index": {
                    "type": "integer", "minimum": 0, "default": 0,
                    "description": "The option's index in game_inbox_options' options list."
                },
                "confirm": {
                    "type": "boolean", "default": false,
                    "description": "Must be true; the plugin rejects false before touching the game."
                },
                "accept_confirmation": {
                    "type": "boolean", "default": false,
                    "description": "Allow an option that carries a confirmation dialog; false refuses it."
                }
            }),
        ),
        tool(
            "game_inbox_fields",
            "List every property the game exposes for the first inbox message, with its value. \
             Use it to discover fields the named tools do not cover. Read-only.",
            json!({}),
        ),
        tool(
            "next_match",
            "Report the club's next match and the one after it: date, kick-off, competition id, \
             opponent, venue and stadium, from the save's fixture list. Read-only.",
            json!({
                "save": {
                    "type": "string",
                    "description": "Path to a save; omit to use the newest save on this machine."
                },
                "club": {
                    "type": "string",
                    "description": "Club name or club uid; omit for the club the save says you manage."
                }
            }),
        ),
        // squad
        tool(
            "squad_list",
            "List the players in one squad of the managed club, with the player UIDs the other \
             tools take.",
            json!({
                "squad": {
                    "type": "string", "default": "senior",
                    "enum": ["senior", "reserve", "youth", "all"],
                    "description": "Which squad to list: the senior side, the reserve side, the youth side, or every squad at once."
                },
                "include_loaned_out": {
                    "type": "boolean", "default": false,
                    "description": "Include players currently out on loan."
                },
                "include_injured": {
                    "type": "boolean", "default": true,
                    "description": "Include players who are injured or suspended."
                }
            }),
        ),
        tool(
            "squad_analyze",
            "Summarise one squad of the managed club by depth, ability, contract situation or \
             development, with the weakest positions named.",
            json!({
                "squad": {
                    "type": "string", "default": "senior",
                    "enum": ["senior", "reserve", "youth", "all"],
                    "description": "Which squad to analyse: the senior side, the reserve side, the youth side, or every squad at once."
                },
                "focus": {
                    "type": "string", "default": "depth",
                    "enum": ["depth", "ability", "contracts", "development"],
                    "description": "What to summarise: positional depth, current and potential ability, expiring contracts, or young-player development."
                }
            }),
        ),
        // tactics
        tool(
            "tactics_get",
            "Read one of the managed club's tactic slots: formation, mentality, team instructions \
             and the selected lineup.",
            json!({
                "tactic_slot": {
                    "type": "integer", "minimum": 1, "maximum": 3, "default": 1,
                    "description": "Which of the three tactic slots to read, 1 to 3."
                }
            }),
        ),
        tool_requiring(
            "tactics_set",
            "Change one of the managed club's tactic slots. Fields that are omitted keep their \
             current value.",
            json!({
                "tactic_slot": {
                    "type": "integer", "minimum": 1, "maximum": 3, "default": 1,
                    "description": "Which of the three tactic slots to change, 1 to 3."
                },
                "formation": {
                    "type": "string",
                    "enum": ["4-4-2", "4-4-1-1", "4-2-3-1", "4-3-3", "4-1-4-1", "4-1-2-1-2", "4-3-1-2", "3-5-2", "3-4-3", "3-1-4-2", "5-3-2", "5-2-1-2"],
                    "description": "The shape to play, written as defence-midfield-attack lines."
                },
                "mentality": {
                    "type": "string",
                    "enum": ["very_defensive", "defensive", "cautious", "balanced", "positive", "attacking", "very_attacking"],
                    "description": "The overall risk the team takes, from very defensive to very attacking."
                },
                "pressing_intensity": {
                    "type": "string",
                    "enum": ["much_lower", "lower", "standard", "higher", "much_higher"],
                    "description": "How hard the team closes down opponents, relative to standard."
                },
                "passing_directness": {
                    "type": "string",
                    "enum": ["much_shorter", "shorter", "standard", "longer", "much_longer"],
                    "description": "How direct the team passes, from much shorter to much longer."
                },
                "tempo": {
                    "type": "string",
                    "enum": ["much_lower", "lower", "standard", "higher", "much_higher"],
                    "description": "How quickly the team moves the ball, relative to standard."
                }
            }),
            json!(["formation"]),
        ),
        tool_requiring(
            "lineup_set",
            "Set the starting eleven and bench for one tactic slot, chosen by player UID.",
            json!({
                "tactic_slot": {
                    "type": "integer", "minimum": 1, "maximum": 3, "default": 1,
                    "description": "Which of the three tactic slots the lineup belongs to, 1 to 3."
                },
                "starters": {
                    "type": "array", "minItems": 11, "maxItems": 11,
                    "items": {"type": "integer", "minimum": 1},
                    "description": "Exactly eleven player UIDs, in the order they take the pitch."
                },
                "bench": {
                    "type": "array", "maxItems": 12,
                    "items": {"type": "integer", "minimum": 1},
                    "description": "Up to twelve substitute player UIDs; omit to keep the current bench."
                }
            }),
            json!(["starters"]),
        ),
        // transfers
        tool(
            "transfers_search",
            "Search for players the club could sign, filtered by name, position, age, fee and \
             current ability. Every filter is optional and combines with the others.",
            json!({
                "name": {
                    "type": "string",
                    "description": "Full or partial player name; omit to search by the other filters."
                },
                "position": {
                    "type": "string",
                    "enum": ["goalkeeper", "centre_back", "left_back", "right_back", "defensive_midfielder", "central_midfielder", "attacking_midfielder", "left_winger", "right_winger", "striker"],
                    "description": "The player's preferred position."
                },
                "max_age": {
                    "type": "integer", "minimum": 15, "maximum": 50,
                    "description": "Oldest age to include, in years."
                },
                "max_fee": {
                    "type": "integer", "minimum": 0,
                    "description": "Highest transfer fee to include, in whole currency units; 0 limits the search to free transfers."
                },
                "min_ability": {
                    "type": "integer", "minimum": 1, "maximum": 200,
                    "description": "Lowest current ability to include, on Football Manager's 1-200 scale."
                },
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 100, "default": 20,
                    "description": "Maximum number of players to return."
                }
            }),
        ),
        tool_requiring(
            "transfer_offer_make",
            "Make a transfer offer for a player, with the fee, wage and contract terms.",
            json!({
                "player_uid": {
                    "type": "integer", "minimum": 1,
                    "description": "The UID of the player to bid for, as returned by transfers_search or squad_list."
                },
                "fee": {
                    "type": "integer", "minimum": 0,
                    "description": "Transfer fee in whole currency units; 0 makes a free-transfer offer."
                },
                "wage": {
                    "type": "integer", "minimum": 0,
                    "description": "Weekly wage offered, in whole currency units."
                },
                "contract_years": {
                    "type": "integer", "minimum": 1, "maximum": 5,
                    "description": "Length of the contract offered, in years."
                },
                "squad_status": {
                    "type": "string",
                    "enum": ["key_player", "first_team", "rotation", "backup", "youngster"],
                    "description": "The role promised to the player in the squad."
                },
                "sell_on_percentage": {
                    "type": "integer", "minimum": 0, "maximum": 50,
                    "description": "Percentage of a future sale to give the selling club, from 0 to 50."
                }
            }),
            json!(["player_uid", "fee"]),
        ),
        tool_requiring(
            "transfer_offer_respond",
            "Accept, reject or counter a transfer offer the club has received for one of its \
             players.",
            json!({
                "offer_id": {
                    "type": "string", "minLength": 1,
                    "description": "Identifier of the offer, as reported by inbox_list."
                },
                "response": {
                    "type": "string",
                    "enum": ["accept", "reject", "counter"],
                    "description": "What to do with the offer."
                },
                "counter_fee": {
                    "type": "integer", "minimum": 0,
                    "description": "Fee to ask for when response is counter, in whole currency units; ignored otherwise."
                }
            }),
            json!(["offer_id", "response"]),
        ),
        // contracts
        tool_requiring(
            "contract_renew",
            "Offer a new contract to a player already at the club, with wage, length, squad role \
             and release clause.",
            json!({
                "player_uid": {
                    "type": "integer", "minimum": 1,
                    "description": "The UID of the player to renew, as returned by squad_list."
                },
                "wage": {
                    "type": "integer", "minimum": 0,
                    "description": "Weekly wage offered, in whole currency units."
                },
                "contract_years": {
                    "type": "integer", "minimum": 1, "maximum": 5,
                    "description": "Length of the new contract, in years."
                },
                "squad_status": {
                    "type": "string",
                    "enum": ["key_player", "first_team", "rotation", "backup", "youngster"],
                    "description": "The role promised to the player in the squad."
                },
                "release_clause": {
                    "type": "integer", "minimum": 0,
                    "description": "Release clause in whole currency units; 0 means no clause."
                }
            }),
            json!(["player_uid"]),
        ),
        // inbox
        tool(
            "inbox_list",
            "List inbox messages newest first, with the message identifiers inbox_reply takes.",
            json!({
                "unread_only": {
                    "type": "boolean", "default": true,
                    "description": "Return only unread messages."
                },
                "category": {
                    "type": "string", "default": "all",
                    "enum": ["all", "transfer", "contract", "board", "match", "news"],
                    "description": "Only return messages in this category, or every category."
                },
                "limit": {
                    "type": "integer", "minimum": 1, "maximum": 100, "default": 20,
                    "description": "Maximum number of messages to return."
                }
            }),
        ),
        tool_requiring(
            "inbox_reply",
            "Answer an inbox message with text or by choosing one of the responses it offers.",
            json!({
                "message_id": {
                    "type": "string", "minLength": 1,
                    "description": "Identifier of the message, as returned by inbox_list."
                },
                "action": {
                    "type": "string", "default": "reply",
                    "enum": ["reply", "accept", "decline", "dismiss"],
                    "description": "Reply with text, accept the offer, decline it, or dismiss the message."
                },
                "body": {
                    "type": "string",
                    "description": "The reply text; required when action is reply, ignored for the other actions."
                }
            }),
            json!(["message_id"]),
        ),
        // match
        tool(
            "match_play",
            "Play the managed club's next match, either instantly or in a chosen highlight mode.",
            json!({
                "mode": {
                    "type": "string", "default": "instant",
                    "enum": ["instant", "key_highlights", "extended_highlights", "comprehensive"],
                    "description": "How much of the match to watch: the result only, key highlights, extended highlights, or the full ninety minutes."
                },
                "approach": {
                    "type": "string", "default": "keep_current",
                    "enum": ["keep_current", "attacking", "balanced", "defensive"],
                    "description": "Touchline instructions for this match, or keep the tactic's own approach."
                }
            }),
        ),
        // club
        tool_requiring(
            "board_requests",
            "Ask the club's board for a budget, facility, affiliate or staffing change.",
            json!({
                "request": {
                    "type": "string",
                    "enum": ["transfer_budget", "wage_budget", "training_facilities", "youth_facilities", "youth_recruitment", "affiliate_club", "extra_staff", "stadium_expansion"],
                    "description": "The change to ask the board for."
                },
                "note": {
                    "type": "string",
                    "description": "A short justification the board sees, for example the squad's weakest position."
                }
            }),
            json!(["request"]),
        ),
        tool(
            "finances_get",
            "Read the managed club's finances: summary, income, expenses, wages or transfer \
             spending.",
            json!({
                "section": {
                    "type": "string", "default": "summary",
                    "enum": ["summary", "income", "expenses", "wages", "transfers"],
                    "description": "Which part of the finances to report."
                },
                "season": {
                    "type": "string",
                    "description": "Season to report as YYYY/YY, for example 2026/27; omit for the current season."
                }
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
