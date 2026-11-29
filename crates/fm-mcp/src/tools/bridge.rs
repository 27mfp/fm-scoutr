//! The bridge-backed tools: ping, the UI tree, and the inbox's read and gated reply ops.
//!
//! Arguments are unpacked here so the dispatch in [`super::call`] stays a table.

use serde_json::Value;

use crate::bridge;

fn text(value: Value) -> String {
    value.to_string()
}

pub fn ping() -> Result<String, String> {
    bridge::ping().map(text)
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
