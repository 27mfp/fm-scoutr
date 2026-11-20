//! Where the saves live, and reading each one's identity.
//!
//! The roots are the ones `tools/differential.py` searches, so the app lists the saves the
//! verification tools already trust. Opening a save costs about 7 ms because the container is
//! memory-mapped and only the two metadata sections are decompressed, which is why discovery
//! can read every save's identity up front instead of guessing from file names.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use fm_core::{Container, SaveInfo};

/// How deep below a save root to look. Saves are copied one or two folders deep by the game
/// and by hand; an unbounded walk would wander into the Proton prefix.
const MAX_DEPTH: usize = 4;

/// One save file and what its metadata sections say about it.
#[derive(Clone)]
pub struct SaveEntry {
    pub path: PathBuf,
    pub name: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub info: Option<SaveInfo>,
    pub error: Option<String>,
    pub read_ms: f64,
}

/// The folders the tools search, in the order they are searched: the live snapshot first, then
/// the test saves, then the Proton prefix's save games folder. `FM27_SCOUT` overrides the
/// scout folder the way `tools/differential.py` allows.
pub fn roots() -> Vec<PathBuf> {
    let scout = std::env::var_os("FM27_SCOUT")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Games/FM27-test/scout")))
        .unwrap_or_else(|| PathBuf::from("Games/FM27-test/scout"));
    let proton = std::env::var_os("HOME")
        .map(|home| {
            PathBuf::from(home).join(
                ".local/share/Steam/steamapps/compatdata/4530370/pfx/drive_c/users/steamuser/\
                 Documents/Sports Interactive/Football Manager 27/games",
            )
        })
        .unwrap_or_default();
    vec![scout.join("state"), scout.parent().map(Path::to_path_buf).unwrap_or_default().join("saves"), proton]
}

/// Read every save below the roots, reporting each one as it is read.
///
/// Order is the roots' order and then the file system's, so the live snapshot is the first row
/// and does not move when a slower disk answer arrives late. Duplicates, which the Proton folder
/// and the test folder can share, are listed once.
pub fn discover(mut found: impl FnMut(SaveEntry)) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for root in roots() {
        let mut here = Vec::new();
        collect(&root, 0, &mut here);
        here.sort();
        for path in here {
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            if !seen.insert(canonical) {
                continue;
            }
            found(read(&path));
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
        size_bytes: 0,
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
