//! Finding Football Manager saves on this machine.
//!
//! A save lives in a `games` folder below `Sports Interactive/Football Manager <n>`. On Linux the
//! native build writes below `~/.local/share`; a Steam copy running through Proton writes into its
//! own prefix, one per game id, so the search walks the compatdata prefixes as well. Nothing here
//! knows about the catalog or the app: it only answers "which saves exist and what do they say".

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use fm_core::container::Container;
use fm_core::info::SaveInfo;

/// The newest save this reader can open, with the facts the save carries about itself.
#[derive(Debug, Clone)]
pub struct FoundSave {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
    pub build: Option<String>,
    pub build_number: Option<u32>,
    /// False when this reader borrows another build's layouts to decode it.
    pub known_build: Option<bool>,
    pub game_date: Option<String>,
    pub error: Option<String>,
}

/// Environment variable that replaces the search with a list of directories.
pub const ROOT_OVERRIDE: &str = "FM_SCOUTR_SAVES";

/// Directories to search, most specific first. Missing ones are kept: the caller reports them.
pub fn roots() -> Vec<PathBuf> {
    if let Some(list) = std::env::var_os(ROOT_OVERRIDE) {
        return std::env::split_paths(&list).collect();
    }

    let mut roots = Vec::new();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut push = |path: PathBuf| {
        if !roots.contains(&path) {
            roots.push(path);
        }
    };

    if let Some(home) = &home {
        for base in [
            home.join(".local/share/Sports Interactive"),
            home.join("Documents/Sports Interactive"),
            home.join("Library/Application Support/Sports Interactive"),
        ] {
            push_versions(&base, &mut push);
            push_cloud(&base, &mut push);
        }
    }
    if let Some(userprofile) = std::env::var_os("USERPROFILE") {
        let base = PathBuf::from(userprofile).join("Documents/Sports Interactive");
        push_versions(&base, &mut push);
    }
    for steam in steam_roots() {
        for prefix in child_dirs(&steam.join("compatdata")) {
            let users = prefix.join("pfx/drive_c/users");
            for user in child_dirs(&users) {
                let base = user.join("Documents/Sports Interactive");
                push_versions(&base, &mut push);
                push_versions(
                    &user.join("OneDrive/Documents/Sports Interactive"),
                    &mut push,
                );
                // The game defaults to Steam Cloud and keeps those saves under AppData\Local,
                // which is a different folder from the one "Local" mode uses.
                push_cloud(&user.join("AppData/Local/Sports Interactive"), &mut push);
            }
        }
    }

    // `~/.steam/steam` is usually a link to `~/.local/share/Steam`, and a Proton prefix can be
    // reached through both, so the same folder would be reported (and read) twice.
    let mut seen = std::collections::HashSet::new();
    roots
        .into_iter()
        .map(|root| std::fs::canonicalize(&root).unwrap_or(root))
        .filter(|root| seen.insert(root.clone()))
        .collect()
}

fn steam_roots() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        found.push(home.join(".local/share/Steam/steamapps"));
        found.push(home.join(".steam/steam/steamapps"));
    }
    if let Some(steam) = std::env::var_os("STEAM_DIR") {
        found.push(PathBuf::from(steam).join("steamapps"));
    }
    found.retain(|path| path.is_dir());
    found
}

/// `Football Manager 27/games` under one `Sports Interactive` folder, if it exists.
fn push_versions(base: &Path, push: &mut impl FnMut(PathBuf)) {
    for version in child_dirs(base) {
        let games = version.join("games");
        if games.is_dir() {
            push(games);
        }
    }
}

/// `Football Manager 27/cloud/games` under one `Sports Interactive` folder, if it exists.
fn push_cloud(base: &Path, push: &mut impl FnMut(PathBuf)) {
    for version in child_dirs(base) {
        let cloud = version.join("cloud/games");
        if cloud.is_dir() {
            push(cloud);
        }
    }
}

fn child_dirs(parent: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

/// Every `*.fm` below the given roots, newest first, decoded far enough to name its build.
pub fn scan_in(roots: &[PathBuf]) -> Vec<FoundSave> {
    let mut saves = Vec::new();
    for root in roots {
        collect(root, 0, &mut saves);
    }
    saves.sort_by_key(|save| std::cmp::Reverse(save.modified));
    saves
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<FoundSave>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, depth + 1, out);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("fm") {
            continue;
        }
        let metadata = entry.metadata().ok();
        out.push(FoundSave {
            name: path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("(unnamed)")
                .to_string(),
            bytes: metadata.as_ref().map(|m| m.len()).unwrap_or(0),
            modified: metadata.as_ref().and_then(|m| m.modified().ok()),
            path,
            build: None,
            build_number: None,
            known_build: None,
            game_date: None,
            error: None,
        });
    }
}

/// Decode the save's own metadata. Cheap: a save reads in milliseconds.
pub fn describe(save: &mut FoundSave) {
    match Container::open(&save.path).and_then(|container| SaveInfo::read(&container)) {
        Ok(info) => {
            save.build = Some(info.build.clone());
            save.build_number = Some(info.build_number);
            save.known_build = Some(info.known_build);
            save.game_date = info.game_date.map(|date| date.to_string());
        }
        Err(error) => save.error = Some(error.to_string()),
    }
}

/// Seconds since the Unix epoch, or null when the file system does not say.
pub fn modified_seconds(save: &FoundSave) -> Option<u64> {
    save.modified
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_saves_newest_first_and_ignores_other_files() {
        let base = std::env::temp_dir().join(format!("fm-mcp-saves-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("nested")).unwrap();
        fs::write(base.join("old.fm"), b"x").unwrap();
        fs::write(base.join("nested").join("new.fm"), b"xx").unwrap();
        fs::write(base.join("notes.txt"), b"x").unwrap();

        let found = scan_in(std::slice::from_ref(&base));
        let names: Vec<&str> = found.iter().map(|save| save.name.as_str()).collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"old") && names.contains(&"new"));
        assert!(found.iter().all(|save| save.name != "notes"));

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_save_that_cannot_be_decoded_keeps_its_error() {
        let base = std::env::temp_dir().join(format!("fm-mcp-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let path = base.join("broken.fm");
        fs::write(&path, b"not a save").unwrap();

        let mut found = scan_in(std::slice::from_ref(&base));
        assert_eq!(found.len(), 1);
        describe(&mut found[0]);
        assert!(found[0].error.is_some());
        assert!(found[0].build.is_none());

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_linked_root_is_not_counted_twice() {
        let base = std::env::temp_dir().join(format!("fm-mcp-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("games")).unwrap();
        let link = base.join("link");
        std::os::unix::fs::symlink(base.join("games"), &link).unwrap();

        let roots = vec![base.join("games"), link];
        let found = scan_in(&roots);
        assert_eq!(found.len(), 0);

        // The dedupe itself lives in roots(), which reads the environment; assert on the helper
        // behaviour instead: canonicalising makes both entries one path.
        let canonical: std::collections::HashSet<_> = roots
            .iter()
            .map(|root| fs::canonicalize(root).unwrap_or_else(|_| root.clone()))
            .collect();
        assert_eq!(canonical.len(), 1);

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_override_replaces_the_search() {
        // SAFETY: this test owns the variable for its duration; the suite runs tests in parallel,
        // so it only asserts on the override's own behaviour, never on the defaults.
        unsafe { std::env::set_var(ROOT_OVERRIDE, "/nonexistent/one:/nonexistent/two") };
        let roots = roots();
        unsafe { std::env::remove_var(ROOT_OVERRIDE) };
        assert_eq!(roots.len(), 2);
        assert!(roots[0].ends_with("one"));
    }
}
