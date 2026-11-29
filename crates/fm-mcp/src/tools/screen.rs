//! The desktop fallback: screenshot, click, key and type on the Linux desktop.
//!
//! A fallback for what has no bridge op, never an alternative path to one.

use serde_json::Value;

use crate::screen;

const WINDOW: &str = "Football Manager";

fn window(arguments: &Value) -> &str {
    arguments
        .get("window")
        .and_then(Value::as_str)
        .unwrap_or(WINDOW)
}

pub fn windows() -> Result<String, String> {
    screen::windows().map(|value| screen::describe("window_list", value))
}

pub fn capture(arguments: &Value) -> Result<String, String> {
    screen::capture(
        window(arguments),
        arguments.get("out").and_then(Value::as_str),
    )
    .map(|value| screen::describe("screen_capture", value))
}

pub fn click(arguments: &Value) -> Result<String, String> {
    screen::click(
        window(arguments),
        arguments.get("x").and_then(Value::as_i64).unwrap_or(-1),
        arguments.get("y").and_then(Value::as_i64).unwrap_or(-1),
    )
    .map(|value| screen::describe("screen_click", value))
}

pub fn key(arguments: &Value) -> Result<String, String> {
    screen::key(
        window(arguments),
        arguments.get("key").and_then(Value::as_str).unwrap_or(""),
        arguments.get("mods").and_then(Value::as_str).unwrap_or(""),
    )
    .map(|value| screen::describe("screen_key", value))
}

pub fn type_text(arguments: &Value) -> Result<String, String> {
    screen::type_text(
        window(arguments),
        arguments.get("text").and_then(Value::as_str).unwrap_or(""),
    )
    .map(|value| screen::describe("screen_type", value))
}
