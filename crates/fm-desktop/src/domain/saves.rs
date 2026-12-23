//! Save discovery, identity reads, career grouping, and Trash removal.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use fm_core::{Container, SaveInfo, backup};

#[derive(Clone, Debug)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareerGroup {
    pub name: String,
    pub saves: Vec<usize>,
}

pub fn move_to_trash(path: &Path) -> Result<(), String> {
    if path.extension() != Some(OsStr::new("fm")) {
        return Err("Only Football Manager .fm save files can be moved to Trash.".into());
    }
    let meta = fs::symlink_metadata(path)
        .map_err(|err| format!("Cannot access {}: {err}", path.display()))?;
    if !meta.file_type().is_file() {
        return Err("The selected save is no longer a regular file.".into());
    }
    trash::delete(path).map_err(|err| format!("Could not move {} to Trash: {err}", path.display()))
}

pub fn roots(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = fm_core::saves::roots();
    for dir in extra {
        if !out.contains(dir) {
            out.push(dir.clone());
        }
    }
    out
}

pub fn discover_cached(roots: &[PathBuf], prev: &[SaveEntry]) -> Vec<SaveEntry> {
    let held: HashMap<&Path, &SaveEntry> = prev.iter().map(|e| (e.path.as_path(), e)).collect();
    let paths = fm_core::saves::find(roots);
    let mut out = Vec::with_capacity(paths.len());
    for p in &paths {
        let m = fs::metadata(p).ok();
        let entry = held
            .get(p.as_path())
            .filter(|e| {
                m.as_ref()
                    .is_some_and(|m| m.len() == e.size_bytes && m.modified().ok() == e.modified)
            })
            .map_or_else(|| read(p), |e| (*e).clone());
        out.push(entry);
    }
    out.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

pub fn read(path: &Path) -> SaveEntry {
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

pub fn last_saved_label(modified: Option<SystemTime>) -> String {
    let Some(m) = modified else {
        return "unknown".into();
    };
    let s = backup::timestamp(m);
    let f = |r: std::ops::Range<usize>| s.get(r).unwrap_or_default();
    let (y, mo, d, h, mi) = (f(0..4), f(4..6), f(6..8), f(9..11), f(11..13));
    format!("{y}-{mo}-{d} {h}:{mi}")
}

pub fn group_saves(entries: &[SaveEntry]) -> Vec<CareerGroup> {
    let mut by_name: HashMap<&str, usize> = HashMap::with_capacity(entries.len());
    let mut groups: Vec<CareerGroup> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let slot = *by_name.entry(&e.name).or_insert_with(|| {
            groups.push(CareerGroup {
                name: e.name.clone(),
                saves: Vec::new(),
            });
            groups.len() - 1
        });
        groups[slot].saves.push(i);
    }
    for g in &mut groups {
        g.saves
            .sort_by(|a, b| entries[*b].modified.cmp(&entries[*a].modified));
    }
    groups.sort_by(|a, b| {
        let m = |g: &CareerGroup| g.saves.first().and_then(|&i| entries.get(i)?.modified);
        m(b).cmp(&m(a)).then_with(|| a.name.cmp(&b.name))
    });
    groups
}
