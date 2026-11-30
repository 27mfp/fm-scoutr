//! Seeing and touching the game window on this Linux desktop.
//!
//! There is no accessibility bridge for a Wine game on Wayland, so this is the sensor and the
//! hand: the `linux_ui.py` driver captures a window with `grim`, moves the cursor and sends mouse
//! buttons through Hyprland's dispatchers, and types with `wtype`. That driver refuses to act
//! unless the window is visible on its monitor and the point is inside it.
//!
//! The driver is a separate process because it needs the session's environment; the server stays a
//! plain stdio program. Point `FM_UI_DRIVER` at it when the default location does not apply.

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

use crate::reply::{Backend, Code, ToolError};

/// Where the driver lives when the server runs from a checkout.
const DEFAULT_DRIVER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../desktop/linux_ui.py");

/// Environment variable that points at the driver instead.
pub const DRIVER_OVERRIDE: &str = "FM_UI_DRIVER";

fn driver() -> PathBuf {
    std::env::var_os(DRIVER_OVERRIDE)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_DRIVER))
}

/// The interpreter that runs the driver. The driver uses only the standard library.
fn python() -> PathBuf {
    std::env::var_os("FM_UI_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/usr/bin/python3"))
}

/// Run one driver action and parse its single JSON line.
fn run(action: &str, arguments: &[String]) -> Result<Value, ToolError> {
    let driver = driver();
    if !driver.is_file() {
        return Err(ToolError::new(
            Code::BackendUnavailable,
            Backend::DesktopFallback,
            format!("the UI driver is missing at {}", driver.display()),
            format!(
                "Set {DRIVER_OVERRIDE} to desktop/linux_ui.py in a checkout of this repository."
            ),
        ));
    }
    let output = Command::new(python())
        .arg(&driver)
        .arg(action)
        .args(arguments)
        .output()
        .map_err(|error| {
            ToolError::new(
                Code::BackendUnavailable,
                Backend::DesktopFallback,
                format!("could not run {}: {error}", driver.display()),
                "Set FM_UI_PYTHON to a Python 3 interpreter.",
            )
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = [stderr.trim(), stdout.trim()]
            .into_iter()
            .find(|text| !text.is_empty())
            .unwrap_or("no output");
        return Err(ToolError::new(
            Code::BackendError,
            Backend::DesktopFallback,
            format!("{action} failed: {detail}"),
            "Call desktop_window_list and check the window is visible on its monitor.",
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(text.trim()).map_err(|error| {
        ToolError::new(
            Code::Internal,
            Backend::DesktopFallback,
            format!("{action} returned no JSON: {error}"),
            "Report this: the desktop driver and the server disagree on the reply format.",
        )
    })
}

/// Every window the compositor knows, with the monitor and workspace it lives on.
pub fn windows() -> Result<Value, ToolError> {
    run("windows", &[])
}

/// Capture the window and report where the image is and how big the window is.
pub fn capture(window: &str, out: Option<&str>) -> Result<Value, ToolError> {
    let mut arguments = vec!["--title".into(), window.into()];
    if let Some(out) = out {
        arguments.push("--out".into());
        arguments.push(out.into());
    }
    run("capture", &arguments)
}

/// Click at window-local coordinates.
pub fn click(window: &str, x: i64, y: i64) -> Result<Value, ToolError> {
    if x < 0 || y < 0 {
        return Err(ToolError::invalid(
            "x and y are window-local and cannot be negative",
            "Pass x and y in the pixels of desktop_capture's image.",
        ));
    }
    let arguments = vec![
        "--title".into(),
        window.into(),
        "--x".into(),
        x.to_string(),
        "--y".into(),
        y.to_string(),
    ];
    run("click", &arguments)
}

/// Press and release one key, optionally with modifiers (`"SUPER"`, `"SHIFT"`, …).
pub fn key(window: &str, key: &str, mods: &str) -> Result<Value, ToolError> {
    let arguments = vec![
        "--title".into(),
        window.into(),
        "--key".into(),
        key.into(),
        "--mods".into(),
        mods.into(),
    ];
    run("key", &arguments)
}

/// Type text into the focused window.
pub fn type_text(window: &str, text: &str) -> Result<Value, ToolError> {
    let arguments = vec![
        "--title".into(),
        window.into(),
        "--text".into(),
        text.into(),
    ];
    run("type", &arguments)
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard};

    use serde_json::json;

    use super::*;

    /// The driver override is process-global, so tests that set it take this lock in turn.
    static ENV: Mutex<()> = Mutex::new(());

    fn env_lock() -> MutexGuard<'static, ()> {
        ENV.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A stand-in driver: answers every action with a fixed JSON line.
    fn fake_driver() -> PathBuf {
        let path = std::env::temp_dir().join(format!("fm-ui-fake-{}.py", std::process::id()));
        std::fs::write(
            &path,
            "import json, sys\nprint(json.dumps({'ok': True, 'action': sys.argv[1]}))\n",
        )
        .unwrap();
        path
    }

    #[test]
    fn a_missing_driver_is_reported_not_panicked() {
        let _lock = env_lock();
        // SAFETY: the guard owns the variable; no other test touches it meantime.
        unsafe { std::env::set_var(DRIVER_OVERRIDE, "/nonexistent/linux_ui.py") };
        let error = windows().unwrap_err();
        unsafe { std::env::remove_var(DRIVER_OVERRIDE) };
        assert!(error.message.contains("missing at"), "{error}");
        assert_eq!(error.code, Code::BackendUnavailable);
    }

    #[test]
    fn a_driver_that_answers_json_is_parsed() {
        let _lock = env_lock();
        let driver = fake_driver();
        // SAFETY: as above; the guard owns the override for its own duration.
        unsafe { std::env::set_var(DRIVER_OVERRIDE, &driver) };
        let value = windows().unwrap();
        unsafe { std::env::remove_var(DRIVER_OVERRIDE) };
        assert_eq!(value["ok"], json!(true));
        assert_eq!(value["action"], json!("windows"));
        std::fs::remove_file(driver).unwrap();
    }

    #[test]
    fn negative_coordinates_are_refused_before_reaching_the_driver() {
        let error = click("Football Manager", -1, 10).unwrap_err();
        assert!(error.message.contains("cannot be negative"));
    }
}
