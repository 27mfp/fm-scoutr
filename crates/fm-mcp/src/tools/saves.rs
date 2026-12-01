//! `save_list`: the saves on this machine, newest first, described by their own metadata.

use serde_json::{Value, json};

use crate::reply::ToolResult;
use crate::save::saves;

pub fn list(arguments: &Value) -> ToolResult {
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 200) as usize;
    let roots = match arguments.get("root").and_then(Value::as_str) {
        Some(root) if !root.trim().is_empty() => vec![std::path::PathBuf::from(root)],
        _ => saves::roots(),
    };
    let mut found = saves::scan_in(&roots);
    let total = found.len();
    found.truncate(limit);
    for save in &mut found {
        saves::describe(save);
    }
    let items: Vec<Value> = found
        .iter()
        .map(|save| {
            json!({
                "name": save.name,
                "path": save.path.display().to_string(),
                "bytes": save.bytes,
                "modified": saves::modified_seconds(save),
                "build": save.build,
                "build_number": save.build_number,
                "known_build": save.known_build,
                "game_date": save.game_date,
                "error": save.error,
            })
        })
        .collect();
    Ok(json!({
        "total": total,
        "returned": items.len(),
        "roots": roots.iter().map(|root| root.display().to_string()).collect::<Vec<_>>(),
        "saves": items,
    }))
}
