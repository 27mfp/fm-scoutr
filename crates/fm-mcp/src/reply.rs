//! The one shape every tool answers in.
//!
//! A tool returns [`ToolResult`]: its own payload on success, or a [`ToolError`] that says what
//! happened and the single next step. [`render`] is the only place either becomes an MCP
//! `CallToolResult`: the payload goes in `structuredContent`, the same JSON goes in a text block for
//! clients that read only `content`, and `isError` marks a failure. JSON-RPC errors are left to
//! `lib.rs` for protocol faults (an unknown tool, malformed params).

use std::fmt;

use serde::Serialize;
use serde_json::{Value, json};

/// The backend a tool's answer comes from (see `GLOSSARY.md`, "Backend").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    SaveReader,
    GameBridge,
    DesktopFallback,
    /// The server itself, or a failure caught before any backend ran.
    None,
}

/// What kind of failure an error is. A closed set: a caller may match on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// The arguments do not fit the tool's input schema or its meaning.
    InvalidArgument,
    /// A named thing is absent: a save, a club, a message, a panel.
    NotFound,
    /// The right call in the wrong game state.
    PreconditionFailed,
    /// The backend is not there: the bridge does not answer, the driver is missing.
    BackendUnavailable,
    /// The backend answered and refused or failed; its own text is the message.
    BackendError,
    /// The backend took the request but did not answer in time.
    Timeout,
    /// A write was sent but reading it back did not show it.
    NotConfirmed,
    /// A bug in this server.
    Internal,
}

impl Code {
    /// Whether repeating the identical call can succeed without the caller changing anything.
    pub fn retryable(self) -> bool {
        matches!(self, Code::BackendUnavailable | Code::Timeout)
    }
}

/// A failed tool call, as the caller sees it.
#[derive(Clone, Debug, Serialize)]
pub struct ToolError {
    pub code: Code,
    /// What happened, with the values involved. No advice.
    pub message: String,
    /// The single next action, naming a tool or an argument. Never empty.
    pub next_step: String,
    pub backend: Backend,
    pub retryable: bool,
    /// Boxed: with the workspace's `preserve_order` a `Value` is large enough to push every
    /// `Result<_, ToolError>` past clippy's `result_large_err` limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<Value>>,
}

impl ToolError {
    pub fn new(
        code: Code,
        backend: Backend,
        message: impl Into<String>,
        next_step: impl Into<String>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            next_step: next_step.into(),
            backend,
            retryable: code.retryable(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(Box::new(details));
        self
    }

    /// The same error with another next step, for a caller that knows a better one.
    pub fn next(mut self, next_step: impl Into<String>) -> Self {
        self.next_step = next_step.into();
        self
    }

    pub fn invalid(message: impl Into<String>, next_step: impl Into<String>) -> Self {
        Self::new(Code::InvalidArgument, Backend::None, message, next_step)
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} Next: {}", self.message, self.next_step)
    }
}

pub type ToolResult = Result<Value, ToolError>;

/// The MCP result for one call.
pub fn render(result: ToolResult) -> Value {
    let (structured, is_error) = match result {
        Ok(Value::Object(object)) => (Value::Object(object), false),
        // structuredContent must be an object; a bare value is carried under `value`.
        Ok(other) => (json!({ "value": other }), false),
        Err(error) => (json!({ "error": error }), true),
    };
    json!({
        "content": [{"type": "text", "text": structured.to_string()}],
        "structuredContent": structured,
        "isError": is_error,
    })
}

/// The JSON Schema of the error object, shared by every tool's `outputSchema`.
pub fn error_schema() -> Value {
    json!({
        "type": "object",
        "required": ["code", "message", "next_step", "backend", "retryable"],
        "properties": {
            "code": {"type": "string", "enum": [
                "invalid_argument", "not_found", "precondition_failed", "backend_unavailable",
                "backend_error", "timeout", "not_confirmed", "internal"
            ]},
            "message": {"type": "string"},
            "next_step": {"type": "string", "minLength": 1},
            "backend": {"type": "string", "enum": ["save_reader", "game_bridge", "desktop_fallback", "none"]},
            "retryable": {"type": "boolean"},
            "details": {"type": "object"}
        }
    })
}

/// A tool's `outputSchema`: its payload's properties on success, or `{"error": ...}` on failure.
///
/// `properties` names the payload's top-level fields loosely (extra fields are allowed), so the
/// schema states what a caller can rely on without pinning every field the game reports.
pub fn output_schema(properties: Value) -> Value {
    let mut properties = match properties {
        Value::Object(object) => object,
        _ => serde_json::Map::new(),
    };
    properties.insert("error".into(), error_schema());
    json!({
        "type": "object",
        "properties": properties,
        "additionalProperties": true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_is_structured_and_mirrored_as_text() {
        let result = render(Ok(json!({"a": 1})));
        assert_eq!(result["structuredContent"], json!({"a": 1}));
        assert_eq!(result["isError"], json!(false));
        let text: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, result["structuredContent"]);
    }

    #[test]
    fn a_bare_value_is_wrapped_in_an_object() {
        let result = render(Ok(json!([1, 2])));
        assert_eq!(result["structuredContent"], json!({"value": [1, 2]}));
    }

    #[test]
    fn an_error_carries_its_code_and_next_step() {
        let result = render(Err(ToolError::new(
            Code::Timeout,
            Backend::GameBridge,
            "slow",
            "Call game_state.",
        )));
        assert_eq!(result["isError"], json!(true));
        let error = &result["structuredContent"]["error"];
        assert_eq!(error["code"], json!("timeout"));
        assert_eq!(error["backend"], json!("game_bridge"));
        assert_eq!(error["retryable"], json!(true));
        assert_eq!(error["next_step"], json!("Call game_state."));
    }
}
