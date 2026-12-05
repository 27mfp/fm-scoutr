//! Where Football Manager writes saves, and the folders a scan searches.
//!
//! The game writes into `Documents/Sports Interactive/<version>/games` — and the cloud copy
//! beside it — under whichever `Documents` the platform gives it: inside a Wine prefix when it
//! runs under Proton, in the home `Documents` for a native install, in `Library/Application
//! Support` on macOS, and in `$USERPROFILE/Documents` or a redirected OneDrive on Windows. The
//! window and the MCP server share this one walk, so a new save location is one edit.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The folders a scan should search, resolved from this machine's environment.
pub fn roots() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let userprofile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let scout = std::env::var_os("FM27_SCOUT").map(PathBuf::from);
    let extra = crate::paths::env_override("FM_SCOUTR_SAVES", "FM_SCOUT_SAVES");
    let steam = std::env::var_os("STEAM_DIR").map(PathBuf::from);
    roots_from(
        home.as_deref(),
        xdg.as_deref(),
        userprofile.as_deref(),
        scout.as_deref(),
        extra.as_deref(),
        steam.as_deref(),
    )
}

/// The save folders the game writes to on this machine, in search order: what a reader named,
/// then the lab folders, then the places an install actually lives.
///
/// The saving rule is that the game writes into `Documents/Sports Interactive/<version>/games`,
/// under whichever `Documents` the platform gives it: inside a Wine prefix when it runs under
/// Proton — one prefix per Steam app id, and the ids change with every version, so no id is
/// written down here — in the home `Documents` for a native Linux or macOS install, in
/// `Library/Application Support` beside the game on macOS, and in `$USERPROFILE/Documents` or a
/// redirected `OneDrive/Documents` on Windows.
///
/// A reader's own list (`FM_SCOUTR_SAVES`) replaces the search: an explicit path is a request,
/// taken as it stands, even where it names nothing yet. The discovered candidates are the opposite — each is
/// probed with `is_dir()` and only the ones that are there are kept, so a `compatdata` folder of
/// a game that never ran, or a Windows path on Linux, costs one failed `is_dir` and no walk.
/// `compatdata` is listed once per Steam library rather than searched, which is what keeps a
/// machine with hundreds of prefixes cheap.
///
/// Every candidate appears once, and the order is fixed, so the live snapshot is the first row of
/// the list whatever else the machine holds.
pub fn roots_from(
    home: Option<&Path>,
    xdg: Option<&Path>,
    userprofile: Option<&Path>,
    scout: Option<&Path>,
    extra: Option<&OsStr>,
    steam_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    // An explicit list replaces the search outright, which is what makes "it finds nothing"
    // answerable: the reader chose the folders, so nothing is discovered behind their back.
    if let Some(extra) = extra {
        return std::env::split_paths(extra)
            .filter(|path| !path.as_os_str().is_empty())
            .collect();
    }
    // `FM27_SCOUT` replaces the lab folder it otherwise points at; both name the same folder, so
    // the live snapshot and the test saves beside it are reached the same way.
    match scout {
        // A folder a reader names is taken as it stands, there or not: it is a request, and one
        // that silently dropped out would leave the reader with an empty list and no line saying
        // why.
        Some(scout) => {
            roots.push(scout.join("state"));
            if let Some(parent) = scout.parent() {
                roots.push(parent.join("saves"));
            }
        }
        // The lab folder is this machine's default rather than a request, so it counts only where
        // it is there.
        None => {
            if let Some(lab) = home.map(|home| home.join("Games/FM27-test/scout")) {
                push_existing(&mut roots, lab.join("state"));
                if let Some(parent) = lab.parent() {
                    push_existing(&mut roots, parent.join("saves"));
                }
            }
        }
    }
    for library in steam_roots_from(home, xdg, steam_dir) {
        roots.extend(proton_games(&library));
    }

    if let Some(home) = home {
        roots.extend(wine_games(&home.join(".wine/drive_c/users")));
        roots.extend(games_roots(&home.join("Documents/Sports Interactive")));
        roots.extend(games_roots(
            &home.join("Library/Application Support/Sports Interactive"),
        ));
    }
    if let Some(userprofile) = userprofile {
        roots.extend(games_roots(
            &userprofile.join("Documents/Sports Interactive"),
        ));
        roots.extend(games_roots(
            &userprofile.join("OneDrive/Documents/Sports Interactive"),
        ));
    }

    let mut seen = HashSet::new();
    roots.retain(|path| {
        let key = path.canonicalize().unwrap_or_else(|_| path.clone());
        seen.insert(key)
    });
    roots
}

/// The Steam roots of this machine, resolved from its environment.
pub fn steam_roots() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let steam = std::env::var_os("STEAM_DIR").map(PathBuf::from);
    #[allow(unused_mut)]
    let mut roots = steam_roots_from(home.as_deref(), xdg.as_deref(), steam.as_deref());
    #[cfg(target_os = "windows")]
    {
        for extra in windows_steam_roots() {
            let key = extra.canonicalize().unwrap_or_else(|_| extra.clone());
            if !roots
                .iter()
                .any(|known| known.canonicalize().unwrap_or_else(|_| known.clone()) == key)
            {
                roots.push(extra);
            }
        }
    }
    roots
}

/// Parse a `reg query` output line for `SteamPath` or `InstallPath` into a `PathBuf`.
pub fn parse_windows_reg_steam_path(stdout: &str) -> Option<PathBuf> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if !(lower.starts_with("steampath") || lower.starts_with("installpath")) {
            continue;
        }
        if let Some((_, rest)) = trimmed.split_once("REG_SZ") {
            let value = rest.trim();
            if !value.is_empty() {
                return Some(PathBuf::from(value));
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn windows_steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for (key, value) in [
        (r"HKCU\Software\Valve\Steam", "SteamPath"),
        (r"HKLM\SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
        (r"HKLM\SOFTWARE\Valve\Steam", "InstallPath"),
    ] {
        if let Ok(output) = std::process::Command::new("reg")
            .args(["query", key, "/v", value])
            .output()
            && output.status.success()
            && let Some(path) =
                parse_windows_reg_steam_path(&String::from_utf8_lossy(&output.stdout))
        {
            roots.push(path);
        }
    }
    for env_key in ["PROGRAMFILES(X86)", "PROGRAMFILES"] {
        if let Some(base) = std::env::var_os(env_key) {
            roots.push(PathBuf::from(base).join("Steam"));
        }
    }
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
    roots.push(PathBuf::from(r"C:\Program Files\Steam"));
    roots
}

/// The places a Linux Steam install keeps its root, each listed once.
///
/// Two names for one root — `~/.steam/steam` is a symlink to it on a Steam install — are listed
/// once, so a root's `compatdata` is read once. The candidates are not probed: a caller reading a
/// file below one learns it is missing by the read.
pub fn steam_roots_from(
    home: Option<&Path>,
    xdg: Option<&Path>,
    steam_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut steam = Vec::new();
    if let Some(xdg) = xdg {
        steam.push(xdg.join("Steam"));
    }
    if let Some(home) = home {
        // `~/.local/share` always, even where `$XDG_DATA_HOME` already names it: the two are the
        // same folder on most desktops and different on some, and the list is deduplicated below.
        steam.push(home.join(".local/share/Steam"));
        steam.push(home.join(".steam/steam"));
        // Flatpak Steam keeps its library inside `.local/share/Steam` under the sandbox folder.
        steam.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        steam.push(home.join(".var/app/com.valvesoftware.Steam/.steam/steam"));
        steam.push(home.join(".var/app/com.valvesoftware.Steam"));
    }
    // `STEAM_DIR` names a Steam root when the usual places do not.
    if let Some(steam_dir) = steam_dir {
        steam.push(steam_dir.to_path_buf());
    }
    let mut seen: HashSet<PathBuf> = HashSet::new();
    steam.retain(|root| seen.insert(root.canonicalize().unwrap_or_else(|_| root.clone())));
    steam
}

/// Keep `path` where it is a folder that is there.
fn push_existing(roots: &mut Vec<PathBuf>, path: PathBuf) {
    if path.is_dir() {
        roots.push(path);
    }
}

/// The `games` folders below one `Sports Interactive` folder that exist, in version-name order.
///
/// Every version keeps its saves under its own folder, so the version is whatever is there rather
/// than a name this crate would have to be taught.
fn games_roots(sports: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(sports) else {
        return Vec::new();
    };
    let mut versions: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    versions.sort();
    versions
        .into_iter()
        .flat_map(|version| [version.join("games"), version.join("cloud/games")])
        .filter(|games| games.is_dir())
        .collect()
}

/// The save folders of a Wine `users` folder: `<users>/<name>/Documents/Sports Interactive/*/games`.
fn wine_games(users: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(users) else {
        return Vec::new();
    };
    let mut names: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    names.sort();
    names
        .into_iter()
        .flat_map(|user| {
            let mut found = games_roots(&user.join("Documents/Sports Interactive"));
            found.extend(cloud_games(&user.join("AppData/Local/Sports Interactive")));
            found
        })
        .collect()
}

/// The `cloud/games` folders below one `Sports Interactive` folder that exist.
fn cloud_games(sports: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(sports) else {
        return Vec::new();
    };
    let mut versions: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    versions.sort();
    versions
        .into_iter()
        .map(|version| version.join("cloud/games"))
        .filter(|games| games.is_dir())
        .collect()
}

/// The save folders of every Proton prefix in one Steam library.
///
/// `steamapps/compatdata` is listed once — one `read_dir` per library, never a search — and each
/// prefix id is then read only as far as `pfx/drive_c/users`, which a prefix that never ran does
/// not have.
fn proton_games(library: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(library.join("steamapps/compatdata")) else {
        return Vec::new();
    };
    let mut prefixes: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    prefixes.sort();
    prefixes
        .into_iter()
        .flat_map(|prefix| wine_games(&prefix.join("pfx/drive_c/users")))
        .collect()
}

#[cfg(test)]
mod root_tests {
    use std::ffi::OsString;
    use std::fs;

    use super::*;

    /// A scratch directory of its own for one test, removed when the test ends. The crate has no
    /// dependency that would provide one, and these tests need real directories for the candidate
    /// rules to see. No test here touches the real environment: every value `roots_from` reads is
    /// handed to it, and the trees are built below this folder.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};

            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "fm-scoutr-saves-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).expect("create the scratch directory");
            Self(path)
        }

        /// Create the folder at `relative`, returning its path.
        fn dir(&self, relative: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(&path).expect("create the folder");
            path
        }

        /// Put a file at `relative`, returning its path.
        fn write(&self, relative: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("a parent directory"))
                .expect("create the file's folder");
            fs::write(&path, b"not a container").expect("write the file");
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The `games` folder of one Proton prefix, as the game lays it out under a Steam library.
    fn proton(library: &str, id: &str, version: &str) -> String {
        format!(
            "{library}/steamapps/compatdata/{id}/pfx/drive_c/users/steamuser/\
             Documents/Sports Interactive/{version}/games"
        )
    }

    #[test]
    fn the_roots_are_every_place_the_game_writes_saves_in_search_order() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        let xdg = scratch.dir("xdg");
        let userprofile = scratch.dir("profile");

        let lab_state = scratch.dir("home/Games/FM27-test/scout/state");
        let lab_saves = scratch.dir("home/Games/FM27-test/saves");
        // Two Proton prefixes in the data home, one per game version, and two that hold no saves.
        scratch.dir("xdg/Steam/steamapps/compatdata/0");
        let fm26 = scratch.dir(&proton("xdg/Steam", "2242570", "Football Manager 26"));
        let fm27 = scratch.dir(&proton("xdg/Steam", "4530370", "Football Manager 27"));
        scratch.dir("xdg/Steam/steamapps/compatdata/730/pfx/drive_c/users/steamuser");
        // Flatpak Steam's own library, and a plain Wine prefix.
        let flatpak = scratch.dir(&proton(
            "home/.var/app/com.valvesoftware.Steam",
            "4530370",
            "Football Manager 27",
        ));
        let wine = scratch.dir(
            "home/.wine/drive_c/users/miguel/Documents/Sports Interactive/Football Manager 27/games",
        );
        // A native install, and Windows' two `Documents`.
        let native = scratch.dir("home/Documents/Sports Interactive/Football Manager 27/games");
        let macos = scratch
            .dir("home/Library/Application Support/Sports Interactive/Football Manager 27/games");
        let windows = scratch.dir("profile/Documents/Sports Interactive/Football Manager 27/games");
        let onedrive =
            scratch.dir("profile/OneDrive/Documents/Sports Interactive/Football Manager 27/games");

        assert_eq!(
            roots_from(
                Some(&home),
                Some(&xdg),
                Some(&userprofile),
                None,
                None,
                None
            ),
            vec![
                lab_state, lab_saves, fm26, fm27, flatpak, wine, native, macos, windows, onedrive
            ]
        );
    }

    #[test]
    fn a_candidate_that_is_not_there_is_not_a_root() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        // A prefix that ran, whose user has no documents folder yet.
        scratch.dir(
            "home/.local/share/Steam/steamapps/compatdata/4530370/pfx/drive_c/users/steamuser",
        );
        // A `Sports Interactive` folder with no game version in it.
        scratch.dir("home/Documents/Sports Interactive");
        assert_eq!(
            roots_from(Some(&home), None, None, None, None, None),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn the_override_replaces_the_search() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        // Folders the reader named that are not there yet: a NAS mount, say.
        let scout = scratch.0.join("nas/scout");
        let older = scratch.0.join("nas/older saves");
        let extra = OsString::from(format!(
            "{}::{}",
            older.display(),
            scout.join("state").display()
        ));
        assert_eq!(
            roots_from(Some(&home), None, None, Some(&scout), Some(&extra), None),
            vec![older, scout.join("state")]
        );
    }

    #[cfg(unix)]
    #[test]
    fn one_library_reached_by_two_paths_is_searched_once() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        let xdg = scratch.dir("xdg");
        let games = scratch.dir(&proton("xdg/Steam", "4530370", "Football Manager 27"));
        // `~/.steam/steam` is a symlink to the library on a Steam install, which is two names for
        // one folder.
        scratch.dir("home/.steam");
        std::os::unix::fs::symlink(
            scratch.0.join("xdg/Steam"),
            scratch.0.join("home/.steam/steam"),
        )
        .expect("link the library");
        assert_eq!(
            roots_from(Some(&home), Some(&xdg), None, None, None, None),
            vec![games]
        );
    }
}
