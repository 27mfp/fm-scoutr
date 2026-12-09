//! A Model Context Protocol server for Football Manager scouting, over stdio.
//!
//! MCP over stdio is one JSON-RPC 2.0 object per line: no `Content-Length` headers, one compact
//! response line per request, and stdout reserved for protocol traffic. Diagnostics go to stderr.

use std::io::{self, BufRead, Write};

use serde::Deserialize;
use serde_json::{Value, json};

/// The MCP revision used by the legacy `initialize` handshake.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

const MODERN_PROTOCOL_VERSION: &str = "2026-07-28";
/// All supported MCP revisions, latest first.
pub const SUPPORTED_VERSIONS: [&str; 2] = [MODERN_PROTOCOL_VERSION, PROTOCOL_VERSION];

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CLIENT_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_CLIENT_INFO: &str = "io.modelcontextprotocol/clientInfo";
const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";
const DISCOVERY_TTL_MS: u64 = 300_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WireProtocol {
    Legacy,
    Modern,
}

pub mod chat_propose;
mod desktop;
pub mod engine;
pub mod fog;
pub mod game;
pub mod instructions;
pub mod reply;
mod save;
pub mod setup;
pub mod tools;
mod validate;
pub mod write_guard;

const SERVER_NAME: &str = "fm-mcp";

/// Limits a host process puts on the server it spawns for someone else's model, such as the
/// window's chat agent. The default leaves every tool and the per-call fog of war as they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    /// The fog of war the host chose. Per-call `fog_of_war` arguments and
    /// `server_fog_of_war_set` cannot change it.
    pub fog_of_war: Option<fog::FogOfWar>,
    /// List and run only read-only tools. A write preview can stage changes in an open game
    /// panel, so write tools are hidden rather than limited to previews.
    pub read_only: bool,
    /// List `chat_propose`, which records a change for the user to review instead of making it.
    /// A chat host that hides the write tools turns this on.
    pub proposals: bool,
}

fn hidden_error(name: &str) -> reply::ToolError {
    reply::ToolError::new(
        reply::Code::PreconditionFailed,
        reply::Backend::None,
        format!("{name} is not available in this session"),
        "Use a read-only tool, or ask the user to make the change in Scoutr's Manage view.",
    )
}

/// Reads that return a save table's or a snapshot's raw rows, hidden fields included. Fog
/// enforcement cannot tell which columns a caller will look at, so a host that pins the fog on
/// hides them.
const RAW_ROW_TOOLS: [&str; 3] = [
    "save_table_read",
    "save_catalog_table_read",
    "save_catalog_compare",
];

impl Policy {
    fn hides(&self, name: &str) -> bool {
        (name == chat_propose::NAME && !self.proposals)
            || (self.read_only && tools::find(name).is_some_and(|tool| !tool.read_only))
            || (self.fog_of_war.is_some() && name == "server_fog_of_war_set")
            || (self.fog_of_war == Some(fog::FogOfWar::On) && RAW_ROW_TOOLS.contains(&name))
    }

    /// Whether `name` cannot be proposed: hidden by the fog rules, ignoring that this host hides
    /// every write tool, which is why it asks for proposals in the first place.
    fn blocks_proposal(&self, name: &str) -> bool {
        Self {
            read_only: false,
            ..*self
        }
        .hides(name)
    }

    fn list(&self, protocol: WireProtocol) -> Vec<Value> {
        tools::describe_for(protocol)
            .iter()
            .filter(|tool| !tool["name"].as_str().is_some_and(|name| self.hides(name)))
            .cloned()
            .map(|mut tool| {
                if self.fog_of_war.is_some()
                    && let Some(props) = tool["inputSchema"]["properties"].as_object_mut()
                {
                    props.remove("fog_of_war");
                }
                tool
            })
            .chain(self.proposals.then(|| chat_propose::describe(self)))
            .collect()
    }

    /// The server instructions, with what this host changed appended so the model does not follow
    /// advice for tools or arguments it no longer has.
    fn instructions(&self) -> String {
        let mut text = instructions::INSTRUCTIONS.to_owned();
        if let Some(mode) = self.fog_of_war {
            text.push_str(&format!(
                "\n\nThis host has set the fog of war to {:?} for the whole session. Do not ask the user about it and do not pass fog_of_war; server_fog_of_war_set is not available.",
                mode.as_str()
            ));
            if mode == fog::FogOfWar::On {
                text.push_str(" The generic table and catalog row reads are hidden.");
            }
        }
        if self.read_only {
            text.push_str("\n\nThis session is read-only: write tools are not available. Describe the change and ask the user to apply it in Scoutr's Manage view.");
        }
        if self.proposals {
            text.push_str("\n\nWrite tools are not available; propose changes with chat_propose and the user applies them in Scoutr.");
        }
        text
    }

    /// Refuse a hidden tool, or pin the host's fog of war onto a modern call that takes one.
    /// Legacy calls read the session's mode, which [`serve_with`] set, and their schemas do not
    /// accept a `fog_of_war` argument.
    fn prepare(
        &self,
        protocol: WireProtocol,
        name: &str,
        arguments: &Value,
    ) -> Result<Value, reply::ToolError> {
        if self.hides(name) {
            return Err(hidden_error(name));
        }
        let mut arguments = arguments.clone();
        if let Some(mode) = self.fog_of_war
            && protocol == WireProtocol::Modern
            && fog::applies_to(name)
        {
            arguments["fog_of_war"] = json!(mode.as_str());
        }
        Ok(arguments)
    }
}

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
    data: Option<Box<Value>>,
}

impl RpcError {
    fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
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

    fn unsupported_version(requested: &str) -> Self {
        Self {
            code: -32022,
            message: "Unsupported protocol version".into(),
            data: Some(Box::new(
                json!({"supported": SUPPORTED_VERSIONS, "requested": requested}),
            )),
        }
    }

    fn response(self, id: Value) -> Value {
        let mut error = json!({"code": self.code, "message": self.message});
        if let Some(data) = self.data {
            error["data"] = *data;
        }
        json!({"jsonrpc": "2.0", "id": id, "error": error})
    }
}

fn success(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn parse_request(line: &str) -> Result<Request, RpcError> {
    let value: Value = serde_json::from_str(line).map_err(RpcError::parse)?;
    if let Some(id) = value.get("id")
        && !(id.is_string() || id.is_i64() || id.is_u64())
    {
        return Err(RpcError::invalid_request("id must be a string or integer"));
    }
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
    handle_stdio_line(line, &mut None, &Policy::default())
}

fn handle_stdio_line(
    line: &str,
    selected: &mut Option<WireProtocol>,
    policy: &Policy,
) -> Option<String> {
    let response = match parse_request(line) {
        Ok(request) => handle_request(request, selected, policy),
        Err(error) => Some(error.response(Value::Null)),
    };
    response.map(|response| response.to_string())
}

fn handle_request(
    request: Request,
    selected: &mut Option<WireProtocol>,
    policy: &Policy,
) -> Option<Value> {
    let id = request.id?;
    let result = dispatch(&request.method, request.params.as_ref(), selected, policy);
    Some(match result {
        Ok(result) => success(id, result),
        Err(error) => error.response(id),
    })
}

fn protocol(method: &str, params: Option<&Value>) -> Result<WireProtocol, RpcError> {
    let meta = params.and_then(|params| params.get("_meta"));
    let has_modern_metadata = meta.is_some_and(|meta| {
        [META_VERSION, META_CLIENT_CAPABILITIES, META_CLIENT_INFO]
            .iter()
            .any(|key| meta.get(key).is_some())
    });
    if method != "server/discover" && !has_modern_metadata {
        return Ok(WireProtocol::Legacy);
    }

    let meta = meta
        .and_then(Value::as_object)
        .ok_or_else(|| RpcError::invalid_params("modern MCP requests require params._meta"))?;
    let version = meta
        .get(META_VERSION)
        .and_then(Value::as_str)
        .ok_or_else(|| {
            RpcError::invalid_params(format!("params._meta requires a string {META_VERSION}"))
        })?;
    if version != MODERN_PROTOCOL_VERSION {
        return Err(RpcError::unsupported_version(version));
    }
    if !meta
        .get(META_CLIENT_CAPABILITIES)
        .is_some_and(Value::is_object)
    {
        return Err(RpcError::invalid_params(format!(
            "params._meta requires an object {META_CLIENT_CAPABILITIES}"
        )));
    }
    Ok(WireProtocol::Modern)
}

fn dispatch(
    method: &str,
    params: Option<&Value>,
    selected: &mut Option<WireProtocol>,
    policy: &Policy,
) -> Result<Value, RpcError> {
    if params.is_some_and(|params| !params.is_object()) {
        return Err(RpcError::invalid_params("params must be an object"));
    }
    let protocol = protocol(method, params)?;
    // Explicit metadata still governs each modern request. The connection only needs to know
    // whether unmarked requests can be interpreted as legacy calls.
    if method == "initialize" && protocol == WireProtocol::Legacy {
        *selected = Some(WireProtocol::Legacy);
    }
    if *selected == Some(WireProtocol::Modern) && protocol == WireProtocol::Legacy {
        return Err(RpcError::invalid_params(
            "modern MCP requests require params._meta",
        ));
    }
    selected.get_or_insert(protocol);
    let mut result = match (protocol, method) {
        (WireProtocol::Legacy, "ping") => json!({}),
        (WireProtocol::Legacy, "initialize") => initialize_result(policy),
        (WireProtocol::Modern, "server/discover") => json!({
            "supportedVersions": SUPPORTED_VERSIONS,
            "capabilities": capabilities(),
            "instructions": policy.instructions(),
        }),
        (_, "tools/list") => {
            if params.is_some_and(|params| params.get("cursor").is_some()) {
                return Err(RpcError::invalid_params("tools/list returns a single page"));
            }
            json!({"tools": policy.list(protocol)})
        }
        (_, "tools/call") => call_tool(protocol, params, policy)?,
        (_, method) => return Err(RpcError::method_not_found(method)),
    };
    if protocol == WireProtocol::Modern {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({(META_SERVER_INFO): server_info()});
        if matches!(method, "server/discover" | "tools/list") {
            result["ttlMs"] = json!(DISCOVERY_TTL_MS);
            result["cacheScope"] = json!("public");
        }
    }
    Ok(result)
}

fn server_info() -> Value {
    json!({"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")})
}

fn capabilities() -> Value {
    json!({"tools": {}})
}

fn initialize_result(policy: &Policy) -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "serverInfo": server_info(),
        "capabilities": capabilities(),
        "instructions": policy.instructions(),
    })
}

fn call_tool(
    protocol: WireProtocol,
    params: Option<&Value>,
    policy: &Policy,
) -> Result<Value, RpcError> {
    let params = params.ok_or_else(|| {
        RpcError::invalid_params("tools/call requires a params object with a name")
    })?;
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params("tools/call requires a string params.name"))?;
    let empty = json!({});
    let arguments = params.get("arguments").unwrap_or(&empty);
    if !arguments.is_object() {
        return Err(RpcError::invalid_params(
            "tools/call params.arguments must be an object",
        ));
    }
    if name == chat_propose::NAME {
        if policy.hides(name) {
            return Ok(reply::render(Err(hidden_error(name))));
        }
        let target = arguments.get("tool").and_then(Value::as_str);
        if target.is_some_and(|target| policy.blocks_proposal(target)) {
            return Ok(reply::render(Err(hidden_error(target.unwrap_or_default()))));
        }
        return Ok(reply::render(chat_propose::run(arguments)));
    }
    if tools::find(name).is_none() {
        return Err(RpcError::invalid_params(format!(
            "unknown tool {name:?}; tools/list names every tool"
        )));
    }
    if let (Some(mode), "server_status") = (policy.fog_of_war, name) {
        return Ok(reply::render(tools::server_status_with(mode)));
    }
    match policy.prepare(protocol, name, arguments) {
        Ok(arguments) => tools::call_for(protocol, name, &arguments).ok_or_else(|| {
            RpcError::invalid_params(format!(
                "unknown tool {name:?}; tools/list names every tool"
            ))
        }),
        Err(error) => Ok(reply::render(Err(error))),
    }
}

/// Serve MCP until the input ends. Every response is one compact line, flushed immediately.
pub fn serve(input: impl BufRead, output: impl Write) -> io::Result<()> {
    serve_with(input, output, Policy::default())
}

/// [`serve`] under a host's [`Policy`]. A pinned fog of war also holds for legacy clients, which
/// read the session's mode.
pub fn serve_with(
    mut input: impl BufRead,
    mut output: impl Write,
    policy: Policy,
) -> io::Result<()> {
    if let Some(mode) = policy.fog_of_war {
        fog::set(mode);
    }
    let mut line = String::new();
    let mut selected = None;
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(response) = handle_stdio_line(trimmed, &mut selected, &policy) {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
