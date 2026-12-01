//! The tools whose answer is read rather than bridged: stored tactics, the next match, and one
//! inbox message (which the bridge resolves through the domain reader in `crate::save::club`).

use serde_json::Value;

use crate::reply::{ToolError, ToolResult};
use crate::save::{club, squad};

fn save(arguments: &Value) -> Result<std::path::PathBuf, ToolError> {
    squad::pick_save(arguments.get("save").and_then(Value::as_str))
}

pub fn tactics(arguments: &Value) -> ToolResult {
    let club = arguments.get("club").and_then(Value::as_str);
    club::tactics_json(&save(arguments)?, club)
}

pub fn save_next_match(arguments: &Value) -> ToolResult {
    let club = arguments.get("club").and_then(Value::as_str);
    club::next_match_json(&save(arguments)?, club)
}

pub fn finances(arguments: &Value) -> ToolResult {
    let club = arguments.get("club").and_then(Value::as_str);
    let section = arguments
        .get("section")
        .and_then(Value::as_str)
        .unwrap_or("summary");
    let season = arguments.get("season").and_then(Value::as_str);
    club::finances_json(&save(arguments)?, club, section, season)
}

pub fn inbox_read(arguments: &Value) -> ToolResult {
    let index = arguments.get("index").and_then(Value::as_i64).unwrap_or(0);
    club::inbox_message(index)
}
