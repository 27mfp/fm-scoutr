//! `fm-scoutr-next` entrypoint.
//!
//! 1. Handles CLI subcommands (`mcp ...`, `acp-gate ...`, `pi-chat ...`) BEFORE GTK/Tauri init
//!    so the same binary acts as the Chat agent's policy-pinned stdio MCP server.
//! 2. Applies a Linux Wayland + NVIDIA DMABUF guard before WebKitGTK initializes so Hyprland
//!    + RTX setups never hit blank-screen DMABUF bugs (opt out with `FM_SCOUTR_KEEP_DMABUF=1`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn apply_nvidia_wayland_guard() {
    use std::env;
    use std::path::Path;

    let keep_dmabuf = env::var("FM_SCOUTR_KEEP_DMABUF")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if keep_dmabuf {
        return;
    }
    let is_wayland = env::var("XDG_SESSION_TYPE")
        .map(|v| v.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false);
    let has_nvidia = Path::new("/proc/driver/nvidia/version").exists();
    let already_set = env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_some();

    if is_wayland && has_nvidia && !already_set {
        // SAFETY: Executed at the very start of `main()` on a single thread, strictly before
        // spawning any background threads or initializing GTK / WebKitGTK / Tauri.
        unsafe {
            env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
    }
}

fn main() -> ExitCode {
    // Serve `mcp`, `acp-gate`, or `pi-chat` on stdio before anything touches stdout or GTK.
    if let Some(code) = fm_chat::serve_if_asked() {
        return code;
    }

    #[cfg(target_os = "linux")]
    apply_nvidia_wayland_guard();

    fm_desktop::run();
    ExitCode::SUCCESS
}
