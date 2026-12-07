//! `server_status`: the build, the backends, and what the save search found.

use serde_json::{Value, json};

use crate::fog::{self, FogOfWar};
use crate::game::bridge;
use crate::instructions::FULL_TRUTH_TOOLS;
use crate::reply::{ToolError, ToolResult};
use crate::save::saves;

/// Changes nothing and never fails: an unreachable bridge is reported, not raised.
pub fn run(_: &Value) -> ToolResult {
    status(fog::get())
}

pub(super) fn status(fog_of_war: FogOfWar) -> ToolResult {
    let roots = saves::roots();
    let found = saves::scan_in(&roots);
    let bridge = match bridge::ping() {
        Ok(reply) => json!({"answering": true, "reply": reply}),
        Err(error) => json!({"answering": false, "error": error}),
    };
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "fog_of_war": fog_of_war.as_str(),
        "backends": {
            "game_bridge": bridge,
            "save_reader": true,
            "desktop_fallback": true,
        },
        "game_bridge_addr": bridge::addr(),
        "save_roots": roots.iter().map(|root| root.display().to_string()).collect::<Vec<_>>(),
        "saves": found.len(),
        "newest_save": found.first().map(|save| save.name.clone()),
    }))
}

/// `server_fog_of_war_set`: record whether the fog of war is `"on"` or `"off"` for this session.
pub fn set_fog_of_war(arguments: &Value) -> ToolResult {
    let raw = arguments
        .get("mode")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            ToolError::invalid(
                "mode must be \"on\" or \"off\"",
                "Pass mode \"on\" (only what the game shows) or \"off\" (full save data).",
            )
        })?;
    let mode = FogOfWar::parse(raw).ok_or_else(|| {
        ToolError::invalid(
            format!("mode {raw:?} is not \"on\" or \"off\""),
            "Pass mode \"on\" or \"off\".",
        )
    })?;
    fog::set(mode);
    Ok(json!({
        "fog_of_war": mode.as_str(),
        "full_truth_tools": FULL_TRUTH_TOOLS,
        "managed_club_only_with_fog": fog::MANAGED_CLUB_ONLY_WITH_FOG,
    }))
}
