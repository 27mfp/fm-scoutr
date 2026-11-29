//! `transfers_search`: the save's players, filtered to what the club could sign.

use serde_json::Value;

use crate::{squad, transfers};

pub fn search(arguments: &Value) -> Result<String, String> {
    let path = squad::pick_save(arguments.get("save").and_then(Value::as_str))?;
    let position = arguments.get("position").and_then(Value::as_str);
    let name = arguments.get("name").and_then(Value::as_str);
    let max_age = arguments
        .get("max_age")
        .and_then(Value::as_u64)
        .map(|value| value as u32);
    let max_fee = arguments
        .get("max_fee")
        .and_then(Value::as_u64)
        .map(|value| value as u32);
    let min_ability = arguments
        .get("min_ability")
        .and_then(Value::as_u64)
        .map(|value| value as u32);
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 100) as usize;
    transfers::search_json(&path, position, name, max_age, max_fee, min_ability, limit)
        .map(|value| value.to_string())
}
