//! The tools whose answer is read rather than bridged: stored tactics, the next match, and one
//! inbox message (which the bridge resolves through the domain reader in `crate::game`).

use serde_json::Value;

use crate::{game, squad};

fn save(arguments: &Value) -> Result<std::path::PathBuf, String> {
    squad::pick_save(arguments.get("save").and_then(Value::as_str))
}

pub fn tactics(arguments: &Value) -> Result<String, String> {
    let club = arguments.get("club").and_then(Value::as_str);
    game::tactics_json(&save(arguments)?, club).map(|value| value.to_string())
}

pub fn next_match(arguments: &Value) -> Result<String, String> {
    let club = arguments.get("club").and_then(Value::as_str);
    game::next_match_json(&save(arguments)?, club).map(|value| value.to_string())
}

pub fn finances(arguments: &Value) -> Result<String, String> {
    let club = arguments.get("club").and_then(Value::as_str);
    let section = arguments
        .get("section")
        .and_then(Value::as_str)
        .unwrap_or("summary");
    let season = arguments.get("season").and_then(Value::as_str);
    game::finances_json(&save(arguments)?, club, section, season).map(|value| value.to_string())
}

pub fn inbox_message(arguments: &Value) -> Result<String, String> {
    let index = arguments.get("index").and_then(Value::as_i64).unwrap_or(0);
    game::inbox_message(index).map(|value| value.to_string())
}
