//! `server_status`: the build, the backends, and what the save search found.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::reply::ToolResult;
use crate::save::saves;

/// Changes nothing and never fails: an unreachable bridge is reported, not raised.
pub fn run(_: &Value) -> ToolResult {
    let roots = saves::roots();
    let found = saves::scan_in(&roots);
    let bridge = match bridge::ping() {
        Ok(reply) => json!({"answering": true, "reply": reply}),
        Err(error) => json!({"answering": false, "error": error}),
    };
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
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
