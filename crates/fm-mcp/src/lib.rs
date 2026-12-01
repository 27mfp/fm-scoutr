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

mod advice;
pub mod bridge;
mod career;
mod game;
mod lineup;
mod match_day;
mod profile;
mod recruitment;
mod registration;
mod reply;
mod saves;
mod screen;
mod squad;
mod tactics;
mod team_sheet;
mod tools;
mod transfers;
mod ui;
mod validate;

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
        "tools/list" => Ok(json!({"tools": tools::describe()})),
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
    tools::call(name, &arguments).ok_or_else(|| {
        RpcError::invalid_params(format!(
            "unknown tool {name:?}; tools/list names every tool"
        ))
    })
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

#[cfg(test)]
mod tests;
