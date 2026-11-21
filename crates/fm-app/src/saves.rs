//! Where the saves live, and reading each one's identity.
//!
//! The roots are the ones `tools/differential.py` searches, so the app lists the saves the
//! verification tools already trust. Opening a save costs about 7 ms because the container is
//! memory-mapped and only the two metadata sections are decompressed, which is why discovery
//! can read every save's identity up front instead of guessing from file names.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use fm_core::backup;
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
    let paths = walk();
    for path in &paths {
        found(read(path));
    }
    paths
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
pub fn stamps() -> Vec<Stamp> {
    walk()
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
    before.len() != after.len()
        || before
            .iter()
            .zip(after)
            .any(|(old, new)| old != new)
}

/// The saves below the roots, in the roots' order and then the file system's, each once: the
/// order the window lists them in and the order a watcher compares them in.
fn walk() -> Vec<PathBuf> {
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
        assert!(stamps_differ(&one, &[stamp("/saves/a.fm", 10, 1), stamp("/saves/b.fm", 5, 9)]));
        // went
        assert!(stamps_differ(&[stamp("/saves/a.fm", 10, 1), stamp("/saves/b.fm", 5, 9)], &one));
        // written again: the game saving over the file it had open
        assert!(stamps_differ(&one, &[stamp("/saves/a.fm", 12, 1)]));
        assert!(stamps_differ(&one, &[stamp("/saves/a.fm", 10, 3)]));
    }
}
