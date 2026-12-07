//! Save discovery, identity reads, folder stamping, and Trash removal.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use fm_core::{Container, SaveInfo, backup};

const MAX_DEPTH: usize = 4;

#[derive(Clone)]
pub struct SaveEntry {
    pub path: PathBuf,
    pub name: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
    pub info: Option<SaveInfo>,
    pub error: Option<String>,
    pub read_ms: f64,
}

pub fn move_to_trash(entry: &SaveEntry) -> Result<(), String> {
    move_to_trash_with(entry, |p| trash::delete(p).map_err(|e| e.to_string()))
}
fn move_to_trash_with(
    e: &SaveEntry,
    mv: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let p = &e.path;
    if p.extension() != Some(OsStr::new("fm")) {
        return Err("Only Football Manager .fm save files can be moved to Trash.".into());
    }
    let m =
        fs::symlink_metadata(p).map_err(|err| format!("Cannot access {}: {err}", p.display()))?;
    if !m.file_type().is_file() {
        return Err(
            "The selected save is no longer a regular file. Rescan before removing it.".into(),
        );
    }
    if m.len() != e.size_bytes || e.modified.is_some_and(|t| m.modified().ok() != Some(t)) {
        return Err("This save has changed since it was listed. Rescan before removing it.".into());
    }
    mv(p).map_err(|err| format!("Could not move {} to Trash: {err}", p.display()))
}
pub fn file_time(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}
pub fn roots() -> Vec<PathBuf> {
    fm_core::saves::roots()
}
pub fn stamps_differ(before: &[Stamp], after: &[Stamp]) -> bool {
    before != after
}
pub fn discover(roots: &[PathBuf], found: impl FnMut(SaveEntry)) -> Vec<PathBuf> {
    discover_cached(roots, &[], found)
}
pub fn last_saved_label(modified: Option<SystemTime>) -> String {
    let Some(m) = modified else {
        return "unknown".into();
    };
    let s = backup::timestamp(m);
    let f = |r: std::ops::Range<usize>| s.get(r).unwrap_or_default();
    let (y, mo, d, h, mi) = (f(0..4), f(4..6), f(6..8), f(9..11), f(11..13));
    format!("{y}-{mo}-{d} {h}:{mi}")
}
pub fn log_roots(roots: &[PathBuf]) {
    if roots.is_empty() {
        println!(
            "fm-scoutr: no save folders found; set FM_SCOUTR_SAVES to the folder holding them"
        );
    }
    for r in roots {
        println!("fm-scoutr: searching for saves in {}", r.display());
    }
}
pub fn discover_cached(
    roots: &[PathBuf],
    prev: &[SaveEntry],
    mut found: impl FnMut(SaveEntry),
) -> Vec<PathBuf> {
    let held: HashMap<&Path, &SaveEntry> = prev.iter().map(|e| (e.path.as_path(), e)).collect();
    let paths = walk_roots(roots);
    for p in &paths {
        let m = fs::metadata(p).ok();
        let entry = held
            .get(p.as_path())
            .filter(|e| {
                m.as_ref()
                    .is_some_and(|m| m.len() == e.size_bytes && m.modified().ok() == e.modified)
            })
            .map_or_else(|| read(p), |e| (*e).clone());
        found(entry);
    }
    paths
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}
pub fn stamps(roots: &[PathBuf]) -> Vec<Stamp> {
    walk_roots(roots)
        .into_iter()
        .map(|path| {
            let m = fs::metadata(&path).ok();
            let (size, modified) = (
                m.as_ref().map_or(0, |m| m.len()),
                m.and_then(|m| m.modified().ok()),
            );
            Stamp {
                path,
                size,
                modified,
            }
        })
        .collect()
}
fn walk_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let (mut seen, mut paths) = (HashSet::new(), Vec::new());
    for root in roots {
        let mut here = Vec::new();
        collect(root, 0, &mut here);
        here.sort();
        for p in here {
            if seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())) {
                paths.push(p);
            }
        }
    }
    paths
}
fn collect(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(folder) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if depth < MAX_DEPTH && !entry.file_name().to_string_lossy().starts_with('.') {
                    collect(&p, depth + 1, out);
                }
            } else if p.extension() == Some(OsStr::new("fm")) {
                out.push(p);
            }
        }
    }
}
fn read(path: &Path) -> SaveEntry {
    let started = Instant::now();
    let m = fs::metadata(path).ok();
    let lossy = |o: Option<&OsStr>| o.map_or_default(|s| s.to_string_lossy().into_owned());
    let (mut name, mut size_bytes) = (lossy(path.file_stem()), m.as_ref().map_or(0, |m| m.len()));
    let res = Container::open(path).and_then(|c| {
        size_bytes = c.file_size();
        let i = SaveInfo::read(&c)?;
        name = c.save_name.clone();
        Ok(i)
    });
    let (info, error) = match res {
        Ok(i) => (Some(i), None),
        Err(e) => (None, Some(e.to_string())),
    };
    SaveEntry {
        path: path.to_path_buf(),
        name,
        file_name: lossy(path.file_name()),
        size_bytes,
        modified: m.and_then(|m| m.modified().ok()),
        info,
        error,
        read_ms: started.elapsed().as_secs_f64() * 1000.0,
    }
}
pub fn describe(e: &SaveEntry) -> String {
    match &e.info {
        Some(i) => format!(
            "{} ({}, {})",
            e.name,
            i.game,
            i.game_date
                .map_or_else(|| "no date".into(), |d| d.to_string())
        ),
        None => format!("{} (unreadable)", e.name),
    }
}

#[cfg(test)]
#[cfg(test)]
mod root_tests {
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
    fn a_save_in_a_root_the_resolver_found_is_discovered() {
        let scratch = TempDir::new();
        let home = scratch.dir("home");
        let xdg = scratch.dir("xdg");
        let games = scratch.dir(&proton("xdg/Steam", "4530370", "Football Manager 27"));
        let save = scratch.write(&format!(
            "{}/Carlos Silva - Benfica.fm",
            proton("xdg/Steam", "4530370", "Football Manager 27")
        ));
        // A file beside the prefix's documents folder, which only the `games` folder is searched
        // for: a walk of the prefix itself would cost hundreds of folders for nothing.
        scratch.write(
            "xdg/Steam/steamapps/compatdata/4530370/pfx/drive_c/users/steamuser/Documents/notes.txt",
        );
        let roots = fm_core::saves::roots_from(Some(&home), Some(&xdg), None, None, None, None);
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
