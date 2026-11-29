//! `squad_list` and `squad_analyze`: one club's players, read from the save.

use serde_json::Value;

use crate::squad::{self, Squad};

/// The squad the arguments name: the managed club unless a club or save is given.
fn read(arguments: &Value) -> Result<Squad, String> {
    let path = squad::pick_save(arguments.get("save").and_then(Value::as_str))?;
    let club = arguments.get("club").and_then(Value::as_str);
    squad::read(&path, club)
}

pub fn list(arguments: &Value) -> Result<String, String> {
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 200) as usize;
    let squad = read(arguments)?;
    Ok(squad::list_json(&squad, limit).to_string())
}

pub fn analyze(arguments: &Value) -> Result<String, String> {
    let squad = read(arguments)?;
    Ok(squad::analyze_json(&squad).to_string())
}
