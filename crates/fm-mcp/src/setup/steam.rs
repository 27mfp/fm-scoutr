//! Where Steam keeps the game, and the launch options it starts the game with.
//!
//! Every read here is of a file Steam writes (`libraryfolders.vdf`, `appmanifest_<id>.acf`,
//! `userdata/<user>/config/localconfig.vdf`). Nothing here writes into Steam's folders: Steam
//! rewrites `localconfig.vdf` from memory while it runs, so an edit there would be lost or worse.

use std::path::{Path, PathBuf};

use super::vdf;

/// Football Manager 27's Steam app id. `FM_STEAM_APP_ID` overrides it.
pub const DEFAULT_APP_ID: &str = "4530370";

/// The app id to look for.
pub fn app_id() -> String {
    std::env::var("FM_STEAM_APP_ID")
        .ok()
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_APP_ID.to_string())
}

/// Every Steam library of these roots: each root itself, then the folders its
/// `libraryfolders.vdf` names (a second disk, say), each listed once.
pub fn libraries(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut push = |path: PathBuf| {
        let key = path.canonicalize().unwrap_or_else(|_| path.clone());
        if !found
            .iter()
            .any(|known| known.canonicalize().unwrap_or_else(|_| known.clone()) == key)
        {
            found.push(path);
        }
    };
    for root in roots {
        if root.join("steamapps").is_dir() {
            push(root.clone());
        }
        let Ok(text) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) else {
            continue;
        };
        let Ok(document) = vdf::parse(&text) else {
            continue;
        };
        let Some(folders) = document.get("libraryfolders") else {
            continue;
        };
        for (_, folder) in folders.entries() {
            if let Some(path) = folder.get("path").and_then(vdf::Node::text) {
                push(PathBuf::from(path));
            }
        }
    }
    found
}

/// The install folder of `app_id` in the first library whose manifest names it.
pub fn game_dir(libraries: &[PathBuf], app_id: &str) -> Option<PathBuf> {
    libraries.iter().find_map(|library| {
        let manifest = library.join(format!("steamapps/appmanifest_{app_id}.acf"));
        let text = std::fs::read_to_string(manifest).ok()?;
        let document = vdf::parse(&text).ok()?;
        let installdir = document.at(&["AppState", "installdir"])?.text()?;
        // The manifest is data: a folder name only, never a path out of `common`.
        let plain = !installdir.is_empty()
            && Path::new(installdir)
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)));
        if !plain {
            return None;
        }
        let dir = library.join("steamapps/common").join(installdir);
        dir.is_dir().then_some(dir)
    })
}

/// The installed Steam `buildid` of `app_id` from `appmanifest_<id>.acf`, if present.
pub fn game_build_id(libraries: &[PathBuf], app_id: &str) -> Option<String> {
    libraries.iter().find_map(|library| {
        let manifest = library.join(format!("steamapps/appmanifest_{app_id}.acf"));
        let text = std::fs::read_to_string(manifest).ok()?;
        let document = vdf::parse(&text).ok()?;
        let build = document.at(&["AppState", "buildid"])?.text()?.trim();
        (!build.is_empty()).then(|| build.to_string())
    })
}

/// What `inspect_launch_options` saw across all Steam user configs: how many `localconfig.vdf`
/// files were readable, and any `LaunchOptions` values set for `app_id`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchOptionsReport {
    pub configs_read: usize,
    pub options: Vec<(PathBuf, String)>,
}

/// Read every user's `localconfig.vdf` under `roots` and report both how many configs were read
/// and any `LaunchOptions` set for `app_id`.
pub fn inspect_launch_options(roots: &[PathBuf], app_id: &str) -> LaunchOptionsReport {
    let mut report = LaunchOptionsReport::default();
    for root in roots {
        let Ok(users) = std::fs::read_dir(root.join("userdata")) else {
            continue;
        };
        let mut users: Vec<PathBuf> = users.flatten().map(|entry| entry.path()).collect();
        users.sort();
        for user in users {
            let config = user.join("config/localconfig.vdf");
            let Ok(text) = std::fs::read_to_string(&config) else {
                continue;
            };
            let Ok(document) = vdf::parse(&text) else {
                continue;
            };
            report.configs_read += 1;
            let options = document
                .at(&[
                    "UserLocalConfigStore",
                    "Software",
                    "Valve",
                    "Steam",
                    "apps",
                    app_id,
                    "LaunchOptions",
                ])
                .and_then(vdf::Node::text);
            if let Some(options) = options {
                report.options.push((config, options.to_string()));
            }
        }
    }
    report
}

/// The launch options each Steam user on these roots has set for `app_id`, as
/// `(localconfig.vdf, options)`. A user who never set any is left out.
pub fn launch_options(roots: &[PathBuf], app_id: &str) -> Vec<(PathBuf, String)> {
    inspect_launch_options(roots, app_id).options
}

/// Whether launch options make Wine load the game folder's `winhttp.dll` (BepInEx's loader)
/// before its own.
pub fn loads_bepinex(options: &str) -> bool {
    let compact: String = options
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
        .collect::<String>()
        .to_ascii_lowercase();
    compact.contains("winedlloverrides=") && compact.contains("winhttp=n,b")
}
