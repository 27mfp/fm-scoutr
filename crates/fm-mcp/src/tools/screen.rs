//! The `desktop_*` tools: screenshot, click, key and type on the Linux desktop.
//!
//! A fallback for what has no bridge op, never an alternative path to one.

use serde_json::Value;

use crate::desktop;
use crate::reply::ToolResult;

const WINDOW: &str = "Football Manager";

fn window(arguments: &Value) -> &str {
    arguments
        .get("window")
        .and_then(Value::as_str)
        .unwrap_or(WINDOW)
}

fn text<'a>(arguments: &'a Value, name: &str) -> &'a str {
    arguments.get(name).and_then(Value::as_str).unwrap_or("")
}

pub fn windows(_: &Value) -> ToolResult {
    desktop::windows()
}

pub fn capture(arguments: &Value) -> ToolResult {
    desktop::capture(
        window(arguments),
        arguments.get("out").and_then(Value::as_str),
    )
}

pub fn click(arguments: &Value) -> ToolResult {
    desktop::click(
        window(arguments),
        arguments.get("x").and_then(Value::as_i64).unwrap_or(-1),
        arguments.get("y").and_then(Value::as_i64).unwrap_or(-1),
    )
}

pub fn key(arguments: &Value) -> ToolResult {
    desktop::key(
        window(arguments),
        text(arguments, "key"),
        text(arguments, "mods"),
    )
}

pub fn type_text(arguments: &Value) -> ToolResult {
    desktop::type_text(window(arguments), text(arguments, "text"))
}
