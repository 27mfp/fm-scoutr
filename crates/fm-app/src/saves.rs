//! Where the saves live, and reading each one's identity.
//!
//! The roots are the folders the game itself writes saves to, on whatever machine the window is
//! running: the Wine/Proton prefix of a Steam install, a native install, a redirected Windows
//! `Documents`, and the folders a reader names outright. [`roots`] resolves them once per scan;
//! [`roots_from`] is the decision itself, so a test can hand it a fake home. Opening a save costs
//! about 7 ms because the container is memory-mapped and only the two metadata sections are
//! decompressed, which is why discovery can read every save's identity up front instead of
//! guessing from file names.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use fm_core::backup;
use fm_core::paths;
use fm_core::{Container, SaveInfo};

/// How deep below a save root to look. Saves are copied one or two folders deep by the game
/// and by hand; an unbounded walk would wander into the Proton prefix.
const MAX_DEPTH: usize = 4;

/// One save file and what its metadata sections say about it.
#[derive(Clone)]
pub struct SaveEntry {
    pub path: PathBuf,
    /// The career, as the save's own container names it, which is not its file name.
    pub name: String,
    pub file_name: String,
    pub size_bytes: u64,
    /// When the machine last received a write to this file: when the game last saved it.
    ///
    /// Two different facts from the in-game date beside it. The in-game date is the football
    /// calendar the save holds inside, so a file written today can still say the season ended on
    /// 2034-06-30; and a file copied or restored by hand keeps its in-game date under a new file
    /// time. A save written after the import of it is exactly that: the same in-game date, a
    /// newer file.
    pub modified: Option<SystemTime>,
    pub info: Option<SaveInfo>,
    pub error: Option<String>,
    pub read_ms: f64,
}

/// Move precisely the discovered save file to the operating system's Trash/Recycle Bin.
/// The path, type, size and recorded modification time are checked immediately before the
/// operation: a save replaced or rewritten since discovery must be scanned again instead.
/// Imported catalog snapshots and backups are intentionally not touched.
pub fn move_to_trash(entry: &SaveEntry) -> Result<(), String> {
    move_to_trash_with(entry, |path| {
        trash::delete(path).map_err(|error| error.to_string())
    })
}

fn move_to_trash_with(
    entry: &SaveEntry,
    move_file: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let path = &entry.path;
    if path.extension() != Some(OsStr::new("fm")) {
        return Err("Only Football Manager .fm save files can be moved to Trash.".into());
    }
    // Do not follow a symlink or let a directory be passed to a Trash API that also accepts
    // folders. A symlink target may be outside the save roots.
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("Cannot access {}: {error}", path.display()))?;
    if !metadata.file_type().is_file() {
        return Err(
            "The selected save is no longer a regular file. Rescan before removing it.".into(),
        );
    }
    if metadata.len() != entry.size_bytes
        || entry
            .modified
            .is_some_and(|recorded| metadata.modified().ok() != Some(recorded))
    {
        return Err("This save has changed since it was listed. Rescan before removing it.".into());
    }
    move_file(path).map_err(|error| format!("Could not move {} to Trash: {error}", path.display()))
}

/// When the file system says a save was last written, or `None` when its metadata carries no
/// usable time.
pub fn file_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
}

/// A save's last-saved time as `YYYY-MM-DD HH:MM`, or `unknown` when the file carries no time.
///
/// Minutes are enough: a reader compares saves with each other, not frames. The clock is UTC —
/// the one SQLite writes `imported_at` on — so a row's last-saved time and a snapshot's import
/// time can be read side by side without arithmetic.
pub fn last_saved_label(modified: Option<SystemTime>) -> String {
    let Some(modified) = modified else {
        return String::from("unknown");
    };
    // `timestamp` always writes `YYYYMMDDTHHMMSSmmmZ`, so every field sits at a fixed offset.
    let stamp = backup::timestamp(modified);
    let field = |from: usize, to: usize| stamp.get(from..to).unwrap_or_default();
    format!(
        "{}-{}-{} {}:{}",
        field(0, 4),
        field(4, 6),
        field(6, 8),
        field(9, 11),
        field(11, 13)
    )
}

/// The folders the walk searches, in the order it searches them, read from this machine.
///
/// Only the reading of the environment is here; the decision is `roots_from`.
pub fn roots() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let userprofile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let scout = std::env::var_os("FM27_SCOUT").map(PathBuf::from);
    let extra = paths::env_override("FM_SCOUTR_SAVES", "FM_SCOUT_SAVES");
    roots_from(
        home.as_deref(),
        xdg.as_deref(),
        userprofile.as_deref(),
        scout.as_deref(),
        extra.as_deref(),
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
/// A reader's own folders come first and are taken as given, even where they name nothing yet: an
/// explicit path is a request, and one that silently drops out leaves the reader looking at an
/// empty list with no line saying why. The discovered candidates are the opposite — each is
/// probed with `is_dir()` and only the ones that are there are kept, so a `compatdata` folder of
/// a game that never ran, or a Windows path on Linux, costs one failed `is_dir` and no walk.
/// `compatdata` is listed once per Steam library rather than searched, which is what keeps a
/// machine with hundreds of prefixes cheap.
///
/// Every candidate appears once, and the order is fixed, so the live snapshot is the first row of
/// the list whatever else the machine holds.
fn roots_from(
    home: Option<&Path>,
    xdg: Option<&Path>,
    userprofile: Option<&Path>,
    scout: Option<&Path>,
    extra: Option<&OsStr>,
) -> Vec<PathBuf> {
    let mut roots = Vec::new();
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
    if let Some(extra) = extra {
        // `FM_SCOUTR_SAVES` is a path list, split at the platform's separator.
        roots.extend(std::env::split_paths(extra).filter(|path| !path.as_os_str().is_empty()));
    }

    let mut steam = Vec::new();
    if let Some(xdg) = xdg {
        steam.push(xdg.join("Steam"));
    }
    if let Some(home) = home {
        // `~/.local/share` always, even where `$XDG_DATA_HOME` already names it: the two are the
        // same folder on most desktops and different on some, and the list is deduplicated below.
        steam.push(home.join(".local/share/Steam"));
        steam.push(home.join(".steam/steam"));
        // Flatpak Steam keeps its own library inside the sandbox's app folder.
        steam.push(home.join(".var/app/com.valvesoftware.Steam"));
    }
    // Two names for one library — `~/.steam/steam` is a symlink to it on a Steam install — are
    // listed once, so a library's `compatdata` is read once.
    let mut libraries: HashSet<PathBuf> = HashSet::new();
    for library in steam {
        let key = library.canonicalize().unwrap_or_else(|_| library.clone());
        if libraries.insert(key) {
            roots.extend(proton_games(&library));
        }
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
        .map(|version| version.join("games"))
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
        .flat_map(|user| games_roots(&user.join("Documents/Sports Interactive")))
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

/// Write the folders a scan will search, one per line, or say that there are none.
///
/// Called where the first scan starts rather than at window start, so a reader reporting "it finds
/// nothing" gets the list the scan actually used without waiting for it to be instrumented.
pub fn log_roots(roots: &[PathBuf]) {
    if roots.is_empty() {
        println!(
            "fm-scoutr: no save folders found; set FM_SCOUTR_SAVES to the folder holding them"
        );
        return;
    }
    for root in roots {
        println!("fm-scoutr: searching for saves in {}", root.display());
    }
}

/// Read every save below the roots, reporting each one as it is read.
///
/// Order is the roots' order and then the file system's, so the live snapshot is the first row
/// and does not move when a slower disk answer arrives late. Duplicates, which the Proton folder
/// and the test folder can share, are listed once.
pub fn discover(roots: &[PathBuf], mut found: impl FnMut(SaveEntry)) -> Vec<PathBuf> {
    let paths = walk_roots(roots);
    for path in &paths {
        found(read(path));
    }
    paths
}

/// Read every save below the roots, reusing the entry already held for a file whose size and
/// write time have not changed.
///
/// A watcher that saw one file change then pays one identity read, not one per save: this is
/// what keeps a refresh immediate on a folder of large careers instead of re-reading every one.
pub fn discover_cached(
    roots: &[PathBuf],
    previous: &[SaveEntry],
    mut found: impl FnMut(SaveEntry),
) -> Vec<PathBuf> {
    let held: std::collections::HashMap<&Path, &SaveEntry> = previous
        .iter()
        .map(|entry| (entry.path.as_path(), entry))
        .collect();
    let paths = walk_roots(roots);
    for path in &paths {
        let entry = held
            .get(path.as_path())
            .filter(|entry| unchanged(entry, path))
            .map(|entry| (*entry).clone())
            .unwrap_or_else(|| read(path));
        found(entry);
    }
    paths
}

/// Whether the file still has the size and write time the entry was read from.
fn unchanged(entry: &SaveEntry, path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    metadata.len() == entry.size_bytes && metadata.modified().ok() == entry.modified
}

/// A save file as the file system describes it, without opening it.
///
/// A watcher compares these to answer "is the list I hold still the list on disk?", and opening
/// every save to answer it would cost the identity read — about 10 ms each — every few seconds
/// for a list that almost never changed. The size and the write time say the same thing for a
/// file the game has just written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
}

/// Every save below the roots, stamped: the walk [`discover`] makes, with no container read.
pub fn stamps(roots: &[PathBuf]) -> Vec<Stamp> {
    walk_roots(roots)
        .into_iter()
        .map(|path| {
            let metadata = std::fs::metadata(&path).ok();
            Stamp {
                size: metadata.as_ref().map(|meta| meta.len()).unwrap_or_default(),
                modified: metadata.and_then(|meta| meta.modified().ok()),
                path,
            }
        })
        .collect()
}

/// Whether the list on disk differs from the list a watcher last read: a save appeared, went, or
/// was written again.
pub fn stamps_differ(before: &[Stamp], after: &[Stamp]) -> bool {
    before.len() != after.len() || before.iter().zip(after).any(|(old, new)| old != new)
}

/// The saves below the roots, in the roots' order and then by path, each once.
fn walk_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for root in roots {
        let mut here = Vec::new();
        collect(root, 0, &mut here);
        here.sort();
        for path in here {
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            if !seen.insert(canonical) {
                continue;
            }
            paths.push(path);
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
        } else if path.extension().is_some_and(|extension| extension == "fm") {
            out.push(path);
        }
    }
}

fn read(path: &Path) -> SaveEntry {
    let started = Instant::now();
    let mut entry = SaveEntry {
        path: path.to_path_buf(),
        name: path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default(),
        file_name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        // Even a save whose container cannot be parsed has a filesystem size. Retain that
        // stamp so removal can detect replacements rather than treating zero as unknown.
        size_bytes: std::fs::metadata(path)
            .map(|metadata| metadata.len())
            .unwrap_or_default(),
        modified: file_time(path),
        info: None,
        error: None,
        read_ms: 0.0,
    };
    let result = Container::open(path).and_then(|container| {
        entry.size_bytes = container.file_size();
        let info = SaveInfo::read(&container)?;
        entry.name = container.save_name.clone();
        Ok(info)
    });
    match result {
        Ok(info) => entry.info = Some(info),
        Err(error) => entry.error = Some(error.to_string()),
    }
    entry.read_ms = started.elapsed().as_secs_f64() * 1000.0;
    entry
}

/// A save's identity as one line, for logs.
pub fn describe(entry: &SaveEntry) -> String {
    match &entry.info {
        Some(info) => format!(
            "{} ({}, {})",
            entry.name,
            info.game,
            info.game_date
                .map(|date| date.to_string())
                .unwrap_or_else(|| "no date".into()),
        ),
        None => format!("{} (unreadable)", entry.name),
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
            roots_from(Some(&home), Some(&xdg), Some(&userprofile), None, None),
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
            roots_from(Some(&home), None, None, None, None),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn a_reader_s_named_folders_come_first_whole_and_once() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        // A folder the reader named that is not there yet: a NAS mount, say.
        let scout = scratch.0.join("nas/scout");
        let older = scratch.0.join("nas/older saves");
        let extra = OsString::from(format!(
            "{}::{}",
            older.display(),
            scout.join("state").display()
        ));
        assert_eq!(
            roots_from(Some(&home), None, None, Some(&scout), Some(&extra)),
            vec![scout.join("state"), scratch.0.join("nas/saves"), older]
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
            roots_from(Some(&home), Some(&xdg), None, None, None),
            vec![games]
        );
    }

    #[test]
    fn a_save_in_a_root_the_resolver_found_is_discovered() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        let xdg = scratch.dir("xdg");
        let games = scratch.dir(&proton("xdg/Steam", "4530370", "Football Manager 27"));
        let save = scratch.write(&format!(
            "{}/Miguel Paulo - Benfica.fm",
            proton("xdg/Steam", "4530370", "Football Manager 27")
        ));
        // A file beside the prefix's documents folder, which only the `games` folder is searched
        // for: a walk of the prefix itself would cost hundreds of folders for nothing.
        scratch.write(
            "xdg/Steam/steamapps/compatdata/4530370/pfx/drive_c/users/steamuser/Documents/notes.txt",
        );
        let roots = roots_from(Some(&home), Some(&xdg), None, None, None);
        assert!(roots.contains(&games));
        assert_eq!(walk_roots(&roots), vec![save]);
    }
}

#[cfg(test)]
mod watch_tests {
    use super::*;

    fn stamp(path: &str, size: u64, at: u64) -> Stamp {
        Stamp {
            path: PathBuf::from(path),
            size,
            modified: Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(at)),
        }
    }

    #[test]
    fn a_list_that_is_the_list_on_disk_is_not_a_change() {
        let saves = [stamp("/saves/a.fm", 10, 1), stamp("/saves/b.fm", 20, 2)];
        assert!(!stamps_differ(&saves, &saves));
        assert!(!stamps_differ(&[], &[]));
    }

    #[test]
    fn a_save_that_appeared_went_or_was_written_again_is_a_change() {
        let one = [stamp("/saves/a.fm", 10, 1)];
        // appeared
        assert!(stamps_differ(
            &one,
            &[stamp("/saves/a.fm", 10, 1), stamp("/saves/b.fm", 5, 9)]
        ));
        // went
        assert!(stamps_differ(
            &[stamp("/saves/a.fm", 10, 1), stamp("/saves/b.fm", 5, 9)],
            &one
        ));
        // written again: the game saving over the file it had open
        assert!(stamps_differ(&one, &[stamp("/saves/a.fm", 12, 1)]));
        assert!(stamps_differ(&one, &[stamp("/saves/a.fm", 10, 3)]));
    }
}

#[cfg(test)]
mod trash_tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempSave {
        dir: PathBuf,
        entry: SaveEntry,
    }

    impl TempSave {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "scoutr-trash-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join("scratch.fm");
            fs::write(&path, b"temporary test save").unwrap();
            Self {
                entry: SaveEntry {
                    path: path.clone(),
                    name: "scratch".into(),
                    file_name: "scratch.fm".into(),
                    size_bytes: fs::metadata(&path).unwrap().len(),
                    modified: file_time(&path),
                    info: None,
                    error: None,
                    read_ms: 0.,
                },
                dir,
            }
        }
    }

    impl Drop for TempSave {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn moves_only_the_chosen_test_save_and_preserves_other_files() {
        let save = TempSave::new();
        let another = save.dir.join("another.fm");
        fs::write(&another, b"another save").unwrap();
        let local_trash = save.dir.join("local-trash.fm");
        move_to_trash_with(&save.entry, |path| {
            fs::rename(path, &local_trash).map_err(|error| error.to_string())
        })
        .unwrap();
        assert!(!save.entry.path.exists());
        assert_eq!(fs::read(&local_trash).unwrap(), b"temporary test save");
        assert_eq!(fs::read(another).unwrap(), b"another save");
    }

    #[test]
    fn rejects_changed_missing_and_non_save_files_without_moving_anything() {
        let save = TempSave::new();
        fs::write(&save.entry.path, b"different content and size").unwrap();
        let result = move_to_trash_with(&save.entry, |_| panic!("stale file moved"));
        assert!(result.unwrap_err().contains("changed"));

        let mut wrong_extension = save.entry.clone();
        wrong_extension.path = save.dir.join("text.txt");
        let result = move_to_trash_with(&wrong_extension, |_| panic!("wrong extension moved"));
        assert!(result.unwrap_err().contains(".fm"));

        fs::remove_file(&save.entry.path).unwrap();
        let result = move_to_trash_with(&save.entry, |_| panic!("missing file moved"));
        assert!(result.unwrap_err().contains("Cannot access"));
    }

    #[test]
    fn reports_trash_errors_and_leaves_the_test_save_in_place() {
        let save = TempSave::new();
        let error = move_to_trash_with(&save.entry, |_| Err("no Trash access".into())).unwrap_err();
        assert!(error.contains("no Trash access"));
        assert!(save.entry.path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_even_when_they_point_to_a_valid_save() {
        let save = TempSave::new();
        let link = save.dir.join("shortcut.fm");
        std::os::unix::fs::symlink(&save.entry.path, &link).unwrap();
        let mut linked = save.entry.clone();
        linked.path = link;
        let error = move_to_trash_with(&linked, |_| panic!("symlink moved")).unwrap_err();
        assert!(error.contains("regular file"));
        assert!(save.entry.path.exists());
    }
}
