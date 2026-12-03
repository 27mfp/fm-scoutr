//! The tools whose answer is read rather than bridged: stored tactics, the next match, and one
//! inbox message (which the bridge resolves through the domain reader in `crate::save::club`).

use serde_json::Value;

use crate::reply::{ToolError, ToolResult};
use crate::save::{club, management, squad};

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

pub fn squad_planner(arguments: &Value) -> ToolResult {
    let season_offset = arguments
        .get("season_offset")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    management::squad_planner_json(&save(arguments)?, season_offset)
}

pub fn training(arguments: &Value) -> ToolResult {
    let team_slot = arguments
        .get("team_slot")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    management::training_json(&save(arguments)?, team_slot)
}

pub fn facilities(arguments: &Value) -> ToolResult {
    let club = arguments.get("club").and_then(Value::as_str);
    management::facilities_json(&save(arguments)?, club)
}

pub fn staff_list(arguments: &Value) -> ToolResult {
    let club = arguments.get("club").and_then(Value::as_str);
    let department = arguments.get("department").and_then(Value::as_str);
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 200) as usize;
    management::staff_list_json(&save(arguments)?, club, department, limit)
}

pub fn youth_and_loans(arguments: &Value) -> ToolResult {
    let club = arguments.get("club").and_then(Value::as_str);
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 200) as usize;
    management::youth_and_loans_json(&save(arguments)?, club, limit)
}

pub fn staff_search(arguments: &Value) -> ToolResult {
    let query = management::StaffSearch {
        department: arguments.get("department").and_then(Value::as_str),
        job: arguments.get("job").and_then(Value::as_str),
        min_ability: arguments.get("min_ability").and_then(Value::as_u64),
        max_wage: arguments.get("max_wage").and_then(Value::as_u64),
        free_agent: arguments.get("free_agent").and_then(Value::as_bool),
        attribute: arguments.get("attribute").and_then(Value::as_str),
        min_attribute: arguments.get("min_attribute").and_then(Value::as_u64),
        include_own_club: arguments
            .get("include_own_club")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        limit: arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(25)
            .clamp(1, 100) as usize,
    };
    management::staff_search_json(&save(arguments)?, &query)
}

pub fn inbox_read(arguments: &Value) -> ToolResult {
    let index = arguments.get("index").and_then(Value::as_i64).unwrap_or(0);
    club::inbox_message(index)
}
