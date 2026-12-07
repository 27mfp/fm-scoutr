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
    handle_stdio_line(line, &mut None)
}

fn handle_stdio_line(line: &str, selected: &mut Option<WireProtocol>) -> Option<String> {
    let response = match parse_request(line) {
        Ok(request) => handle_request(request, selected),
        Err(error) => Some(error.response(Value::Null)),
    };
    response.map(|response| response.to_string())
}

fn handle_request(request: Request, selected: &mut Option<WireProtocol>) -> Option<Value> {
    let id = request.id?;
    let result = dispatch(&request.method, request.params.as_ref(), selected);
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
        (WireProtocol::Legacy, "initialize") => initialize_result(),
        (WireProtocol::Modern, "server/discover") => json!({
            "supportedVersions": SUPPORTED_VERSIONS,
            "capabilities": capabilities(),
            "instructions": instructions::INSTRUCTIONS,
        }),
        (_, "tools/list") => {
            if params.is_some_and(|params| params.get("cursor").is_some()) {
                return Err(RpcError::invalid_params("tools/list returns a single page"));
            }
            json!({"tools": tools::describe_for(protocol)})
        }
        (_, "tools/call") => call_tool(protocol, params)?,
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

fn initialize_result() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "serverInfo": server_info(),
        "capabilities": capabilities(),
        "instructions": instructions::INSTRUCTIONS,
    })
}

fn call_tool(protocol: WireProtocol, params: Option<&Value>) -> Result<Value, RpcError> {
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
    tools::call_for(protocol, name, arguments).ok_or_else(|| {
        RpcError::invalid_params(format!(
            "unknown tool {name:?}; tools/list names every tool"
        ))
    })
}

/// Serve MCP until the input ends. Every response is one compact line, flushed immediately.
pub fn serve(mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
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
        if let Some(response) = handle_stdio_line(trimmed, &mut selected) {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
