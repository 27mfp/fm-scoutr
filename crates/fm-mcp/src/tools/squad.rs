//! `squad_list` and `squad_analyze`: one club's players, read from the save.

use serde_json::Value;

use crate::squad;

pub fn list(arguments: &Value) -> Result<String, String> {
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 200) as usize;
    let path = squad::pick_save(arguments.get("save").and_then(Value::as_str))?;
    let club = arguments.get("club").and_then(Value::as_str);
    let squad = squad::read(&path, club)?;
    Ok(squad::list_json(&squad, limit).to_string())
}

pub fn analyze(arguments: &Value) -> Result<String, String> {
    let path = squad::pick_save(arguments.get("save").and_then(Value::as_str))?;
    let club = arguments.get("club").and_then(Value::as_str);
    let squad = squad::read(&path, club)?;
    Ok(squad::analyze_json(&squad).to_string())
}
