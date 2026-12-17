//! `save_transfers_search`: the save's players, filtered to what the club could sign.

use serde_json::Value;

use crate::reply::ToolResult;
use crate::save::{squad, transfers};

pub fn search(arguments: &Value) -> ToolResult {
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
    let domestic_only = arguments
        .get("domestic_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let contract_expiry_months = arguments
        .get("contract_expiry_months")
        .map(|raw| {
            raw.as_u64()
                .filter(|value| (1..=24).contains(value))
                .map(|value| value as u32)
                .ok_or_else(|| {
                    crate::reply::ToolError::invalid(
                        "contract_expiry_months must be an integer from 1 to 24",
                        "Pass a value between 1 and 24 or omit it.",
                    )
                })
        })
        .transpose()?;
    let league = arguments
        .get("league")
        .map(transfers::League::resolve)
        .transpose()?;
    let path = squad::pick_save(arguments.get("save").and_then(Value::as_str))?;
    transfers::search_json(
        &path,
        &transfers::Search {
            position,
            name,
            max_age,
            max_fee,
            min_ability,
            domestic_only,
            contract_expiry_months,
            league,
            limit,
        },
    )
}
