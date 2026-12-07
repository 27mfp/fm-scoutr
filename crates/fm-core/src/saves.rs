//! Where Football Manager writes saves, and the folders a scan searches.
//!
//! The game writes into `Sports Interactive/<version>/games` and `cloud/games` under whichever
//! user data folder the platform gives it: inside a Wine prefix when it runs under Proton (across
//! primary Steam installs and any secondary libraries in `libraryfolders.vdf`), in `~/Documents`
//! or `~/.local/share` for a native Linux install, in `~/Documents` or `Library/Application
//! Support` on macOS, and in `$USERPROFILE/Documents`, a redirected OneDrive, or
//! `$USERPROFILE/AppData/Local` (Steam Cloud) on Windows. The window and the MCP server share this
//! one walk, so a new save location is one edit.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The folders a scan should search, resolved from this machine's environment.
pub fn roots() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let userprofile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let localappdata = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let extra = crate::paths::env_override("FM_SCOUTR_SAVES", "FM_SCOUT_SAVES");
    let steam = std::env::var_os("STEAM_DIR").map(PathBuf::from);
    roots_from(
        home.as_deref(),
        xdg.as_deref(),
        userprofile.as_deref(),
        localappdata.as_deref(),
        extra.as_deref(),
        steam.as_deref(),
    )
}

/// The official save folders the game writes to on this machine, in search order: what a reader
/// named explicitly (`FM_SCOUTR_SAVES`), or every official Football Manager save location that
/// exists on disk.
///
/// The saving rule is that the game writes into `Sports Interactive/<version>/games` (and
/// `cloud/games` beside it) under whichever user data folder the platform gives it: inside a Wine
/// prefix when it runs under Proton — one prefix per Steam app id across the primary Steam root
/// and every secondary library declared in `steamapps/libraryfolders.vdf`, and the ids change with
/// every version, so no id is written down here — in `~/Documents` or `~/.local/share` (and
/// `$XDG_DATA_HOME`) for a native Linux install, in `~/Documents` or `Library/Application Support`
/// on macOS, and in `$USERPROFILE/Documents`, a redirected `OneDrive/Documents`, or
/// `$USERPROFILE/AppData/Local` / `$LOCALAPPDATA` (Steam Cloud) on Windows.
///
/// A reader's own list (`FM_SCOUTR_SAVES`) replaces the search: an explicit path is a request,
/// taken as it stands, even where it names nothing yet. The discovered candidates are the opposite
/// — each is probed with `is_dir()` and only the ones that are there are kept, so a `compatdata`
/// folder of a game that never ran, or a Windows path on Linux, costs one failed `is_dir` and no
/// walk. `compatdata` is listed once per Steam library rather than searched, which is what keeps a
/// machine with hundreds of prefixes cheap.
///
/// Every candidate appears once, and the order is fixed.
pub fn roots_from(
    home: Option<&Path>,
    xdg: Option<&Path>,
    userprofile: Option<&Path>,
    localappdata: Option<&Path>,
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
    for library in steam_libraries(home, xdg, steam_dir) {
        roots.extend(proton_games(&library));
    }

    if let Some(home) = home {
        roots.extend(wine_games(&home.join(".wine/drive_c/users")));
        roots.extend(games_roots(&home.join("Documents/Sports Interactive")));
        roots.extend(games_roots(&home.join(".local/share/Sports Interactive")));
        roots.extend(games_roots(
            &home.join("Library/Application Support/Sports Interactive"),
        ));
    }
    if let Some(xdg) = xdg {
        roots.extend(games_roots(&xdg.join("Sports Interactive")));
    }
    if let Some(userprofile) = userprofile {
        roots.extend(games_roots(
            &userprofile.join("Documents/Sports Interactive"),
        ));
        roots.extend(games_roots(
            &userprofile.join("OneDrive/Documents/Sports Interactive"),
        ));
        roots.extend(cloud_games(
            &userprofile.join("AppData/Local/Sports Interactive"),
        ));
    }
    if let Some(localappdata) = localappdata {
        roots.extend(cloud_games(&localappdata.join("Sports Interactive")));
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

/// All Steam library roots to probe for Proton prefixes: the primary Steam roots plus any
/// secondary library folders declared in each root's `steamapps/libraryfolders.vdf`, deduplicated.
fn steam_libraries(
    home: Option<&Path>,
    xdg: Option<&Path>,
    steam_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    let mut seen = HashSet::new();
    for root in steam_roots_from(home, xdg, steam_dir) {
        let secondary = steam_library_folders(&root);
        let root_key = root.canonicalize().unwrap_or_else(|_| root.clone());
        if seen.insert(root_key) {
            libraries.push(root);
        }
        for extra in secondary {
            let key = extra.canonicalize().unwrap_or_else(|_| extra.clone());
            if seen.insert(key) {
                libraries.push(extra);
            }
        }
    }
    libraries
}

/// Secondary Steam library paths listed in `<steam_root>/steamapps/libraryfolders.vdf`.
fn steam_library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let vdf = steam_root.join("steamapps/libraryfolders.vdf");
    let Ok(contents) = std::fs::read_to_string(vdf) else {
        return Vec::new();
    };
    parse_libraryfolders_vdf(&contents)
}

/// Parse `"path" "<dir>"` entries from a Steam `libraryfolders.vdf` file.
pub fn parse_libraryfolders_vdf(contents: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in contents.lines() {
        let Some((key, value)) = parse_vdf_kv_line(line) else {
            continue;
        };
        if key.eq_ignore_ascii_case("path") && !value.is_empty() {
            paths.push(PathBuf::from(value));
        }
    }
    paths
}

fn parse_vdf_quoted(input: &str) -> Option<(String, &str)> {
    let rest = input.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => return None,
            },
            '"' => return Some((out, chars.as_str())),
            other => out.push(other),
        }
    }
    None
}

fn parse_vdf_kv_line(line: &str) -> Option<(String, String)> {
    let (key, rest) = parse_vdf_quoted(line)?;
    let (value, _) = parse_vdf_quoted(rest)?;
    Some((key, value))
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

/// How many folders below a root a scan descends. The game writes saves two or three levels
/// below the folders [`roots`] returns; four leaves room for a user's own subfolders.
pub const MAX_DEPTH: usize = 4;

/// Every `.fm` file below `roots`, each listed once: per root in path order, dot-folders skipped,
/// at most [`MAX_DEPTH`] folders deep. A file reached through two roots (a symlink, or a root
/// nested in another) is kept at its first path. The window and `fm saves` share this walk.
pub fn find(roots: &[PathBuf]) -> Vec<PathBuf> {
    let (mut seen, mut paths) = (HashSet::new(), Vec::new());
    for root in roots {
        let mut here = Vec::new();
        collect(root, 0, &mut here);
        here.sort();
        for path in here {
            if seen.insert(path.canonicalize().unwrap_or_else(|_| path.clone())) {
                paths.push(path);
            }
        }
    }
    paths
}

fn collect(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < MAX_DEPTH && !entry.file_name().to_string_lossy().starts_with('.') {
                collect(&path, depth + 1, out);
            }
        } else if path.extension() == Some(OsStr::new("fm")) {
            out.push(path);
        }
    }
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

        /// Write text at `relative`, returning its path.
        fn write_text(&self, relative: &str, text: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("a parent directory"))
                .expect("create the file's folder");
            fs::write(&path, text).expect("write the file");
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

    /// The Steam Cloud `cloud/games` folder of one Proton prefix.
    fn proton_cloud(library: &str, id: &str, version: &str) -> String {
        format!(
            "{library}/steamapps/compatdata/{id}/pfx/drive_c/users/steamuser/\
             AppData/Local/Sports Interactive/{version}/cloud/games"
        )
    }

    #[test]
    fn the_roots_are_every_official_save_location_in_search_order() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        let xdg = scratch.dir("xdg");
        let userprofile = scratch.dir("profile");

        // Machine-local lab directories must NOT be discovered by default.
        let lab_state = scratch.dir("home/Games/FM27-test/scout/state");
        let lab_saves = scratch.dir("home/Games/FM27-test/saves");

        // Two Proton prefixes in the primary Steam root, one with Steam Cloud too, and two empty.
        scratch.dir("xdg/Steam/steamapps/compatdata/0");
        let fm26 = scratch.dir(&proton("xdg/Steam", "2242570", "Football Manager 26"));
        let fm27 = scratch.dir(&proton("xdg/Steam", "4530370", "Football Manager 27"));
        let fm27_cloud = scratch.dir(&proton_cloud("xdg/Steam", "4530370", "Football Manager 27"));
        scratch.dir("xdg/Steam/steamapps/compatdata/730/pfx/drive_c/users/steamuser");

        // A secondary Steam library declared in libraryfolders.vdf.
        let secondary_lib = scratch.dir("mnt/SteamLibrary");
        let secondary_fm27 = scratch.dir(&proton(
            "mnt/SteamLibrary",
            "4530370",
            "Football Manager 27",
        ));
        let secondary_cloud = scratch.dir(&proton_cloud(
            "mnt/SteamLibrary",
            "4530370",
            "Football Manager 27",
        ));
        scratch.write_text(
            "xdg/Steam/steamapps/libraryfolders.vdf",
            &format!(
                "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
                xdg.join("Steam").display(),
                secondary_lib.display(),
            ),
        );

        // Flatpak Steam's own library, and a plain Wine prefix.
        let flatpak = scratch.dir(&proton(
            "home/.var/app/com.valvesoftware.Steam",
            "4530370",
            "Football Manager 27",
        ));
        let wine = scratch.dir(
            "home/.wine/drive_c/users/miguel/Documents/Sports Interactive/Football Manager 27/games",
        );

        // Native Linux (Documents, ~/.local/share, XDG_DATA_HOME), macOS, and Windows
        // (Documents, OneDrive, and AppData/Local Steam Cloud).
        let native_docs =
            scratch.dir("home/Documents/Sports Interactive/Football Manager 27/games");
        let native_local =
            scratch.dir("home/.local/share/Sports Interactive/Football Manager 27/games");
        let native_local_cloud =
            scratch.dir("home/.local/share/Sports Interactive/Football Manager 27/cloud/games");
        let macos = scratch
            .dir("home/Library/Application Support/Sports Interactive/Football Manager 27/games");
        let xdg_native = scratch.dir("xdg/Sports Interactive/Football Manager 27/games");
        let windows = scratch.dir("profile/Documents/Sports Interactive/Football Manager 27/games");
        let onedrive =
            scratch.dir("profile/OneDrive/Documents/Sports Interactive/Football Manager 27/games");
        let windows_cloud =
            scratch.dir("profile/AppData/Local/Sports Interactive/Football Manager 27/cloud/games");

        let found = roots_from(
            Some(&home),
            Some(&xdg),
            Some(&userprofile),
            None,
            None,
            None,
        );
        assert!(!found.contains(&lab_state), "lab state must not be added");
        assert!(!found.contains(&lab_saves), "lab saves must not be added");
        assert_eq!(
            found,
            vec![
                fm26,
                fm27,
                fm27_cloud,
                secondary_fm27,
                secondary_cloud,
                flatpak,
                wine,
                native_docs,
                native_local,
                native_local_cloud,
                macos,
                xdg_native,
                windows,
                onedrive,
                windows_cloud,
            ]
        );
    }

    #[test]
    fn windows_localappdata_redirect_is_probed_and_deduplicated() {
        let scratch = TempDir::new();
        let userprofile = scratch.dir("profile");
        let localappdata = scratch.dir("redirected-local");
        let default_cloud =
            scratch.dir("profile/AppData/Local/Sports Interactive/Football Manager 27/cloud/games");
        let redirected_cloud =
            scratch.dir("redirected-local/Sports Interactive/Football Manager 27/cloud/games");

        assert_eq!(
            roots_from(
                None,
                None,
                Some(&userprofile),
                Some(&localappdata),
                None,
                None,
            ),
            vec![default_cloud, redirected_cloud]
        );
    }

    #[test]
    fn libraryfolders_vdf_parser_handles_linux_and_windows_paths() {
        let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"/home/user/.local/share/Steam"
		"label"		""
	}
	"1"
	{
		"path"		"/mnt/extra drive/SteamLibrary"
	}
	"2"
	{
		"path"		"D:\\Games\\SteamLibrary"
	}
}
"#;
        assert_eq!(
            parse_libraryfolders_vdf(vdf),
            vec![
                PathBuf::from("/home/user/.local/share/Steam"),
                PathBuf::from("/mnt/extra drive/SteamLibrary"),
                PathBuf::from(r"D:\Games\SteamLibrary"),
            ]
        );
    }

    #[test]
    fn a_candidate_that_is_not_there_is_not_a_root() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        // Machine-local lab directories are ignored even if present.
        scratch.dir("home/Games/FM27-test/scout/state");
        scratch.dir("home/Games/FM27-test/saves");
        // A prefix that ran, whose user has no documents folder yet.
        scratch.dir(
            "home/.local/share/Steam/steamapps/compatdata/4530370/pfx/drive_c/users/steamuser",
        );
        // A `Sports Interactive` folder with no game version in it.
        scratch.dir("home/Documents/Sports Interactive");
        scratch.dir("home/.local/share/Sports Interactive");
        assert_eq!(
            roots_from(Some(&home), None, None, None, None, None),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn the_override_replaces_the_search() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        // Even with an official folder present, an explicit override replaces the search.
        scratch.dir("home/Documents/Sports Interactive/Football Manager 27/games");
        // Folders the reader named that are not there yet: a NAS mount, say.
        let first = scratch.0.join("nas/older saves");
        let second = scratch.0.join("nas/career");
        let extra = OsString::from(format!("{}::{}", first.display(), second.display()));
        assert_eq!(
            roots_from(Some(&home), None, None, None, Some(&extra), None),
            vec![first, second]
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

    #[test]
    fn find_lists_each_save_once_and_skips_dot_folders_and_other_files() {
        let temp = TempDir::new();
        let save = temp.write_text("games/one.fm", "");
        let nested = temp.write_text("games/career/two.fm", "");
        temp.write_text("games/.hidden/three.fm", "");
        temp.write_text("games/notes.txt", "");
        temp.write_text("a/b/c/d/e/f/too-deep.fm", "");
        let games = temp.dir("games");
        // The same folder twice is still one listing of each save.
        assert_eq!(find(&[games.clone(), games]), vec![nested, save]);
        assert!(find(&[temp.0.join("a")]).is_empty());
    }
}
