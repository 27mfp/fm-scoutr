//! `fm_status`: the build, the backends, and what the save search found.

use serde_json::json;

use crate::bridge;
use crate::saves;

pub fn text() -> String {
    let roots = saves::roots();
    let found = saves::scan_in(&roots);
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "backends": {
            "game_bridge": true,
            "save_files": true,
            "catalog": false,
        },
        "game_bridge_addr": bridge::addr(),
        "save_roots": roots.iter().map(|root| root.display().to_string()).collect::<Vec<_>>(),
        "saves": found.len(),
        "newest_save": found.first().map(|save| save.name.clone()),
    })
    .to_string()
}
