//! App and CLI data locations, including paths from before the rename.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Read a Scoutr setting, accepting the previous environment variable as a fallback.
pub fn env_override(name: &str, previous_name: &str) -> Option<OsString> {
    std::env::var_os(name).or_else(|| std::env::var_os(previous_name))
}

/// Use the default location for new data and find existing data in its original location.
pub fn data_path(data_home: &Path, name: &str) -> PathBuf {
    let path = data_home.join("fm-scoutr").join(name);
    if path.exists() {
        return path;
    }
    let previous = data_home.join("fm-scout").join(name);
    if previous.exists() { previous } else { path }
}

/// Use the default config directory for new settings and find existing ones in the old name.
pub fn config_path(config_home: &Path, name: &str) -> PathBuf {
    let path = config_home.join("fm-scoutr").join(name);
    if path.exists() {
        return path;
    }
    let previous = config_home.join("fm-scout").join(name);
    if previous.exists() { previous } else { path }
}
