//! The shortlist: the players a reader has starred, kept per career by player uid.
//!
//! It is the reader's own list, not the game's: it lives in a file of its own under the data
//! directory and is never written into a save. A career is the name the save's container stores,
//! so every save and snapshot of one playthrough shares a shortlist — and two playthroughs saved
//! under the same name share one too, since the name is the only career identity a save exposes
//! (see the Shortlist paragraph of `docs/app.md`) — and the player uid is the
//! game's own key, which outlives a re-import. The file is replaced atomically: a crash mid-write
//! leaves the previous list rather than half of a new one.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortlist {
    /// Career name to the uids starred in it.
    careers: BTreeMap<String, BTreeSet<i64>>,
}

impl Shortlist {
    pub fn contains(&self, career: &str, uid: i64) -> bool {
        self.careers
            .get(career)
            .is_some_and(|players| players.contains(&uid))
    }

    /// Star the player, or unstar him if he was starred. Returns whether he is starred now.
    pub fn toggle(&mut self, career: &str, uid: i64) -> bool {
        let players = self.careers.entry(career.to_owned()).or_default();
        let starred = players.insert(uid);
        if !starred {
            players.remove(&uid);
        }
        if players.is_empty() {
            self.careers.remove(career);
        }
        starred
    }

    /// Star the player; returns whether he was not starred before.
    pub fn add(&mut self, career: &str, uid: i64) -> bool {
        self.careers
            .entry(career.to_owned())
            .or_default()
            .insert(uid)
    }

    /// Unstar the player; returns whether he was starred. A career left empty is dropped.
    pub fn remove(&mut self, career: &str, uid: i64) -> bool {
        let Some(players) = self.careers.get_mut(career) else {
            return false;
        };
        let removed = players.remove(&uid);
        if players.is_empty() {
            self.careers.remove(career);
        }
        removed
    }

    /// Every career with a starred player, in name order, with its uids in order.
    pub fn careers(&self) -> impl Iterator<Item = (&str, &BTreeSet<i64>)> {
        self.careers
            .iter()
            .map(|(career, players)| (career.as_str(), players))
    }

    /// The career's starred uids, for the table and the Shortlist only filter.
    pub fn players(&self, career: &str) -> HashSet<i64> {
        self.careers
            .get(career)
            .map(|players| players.iter().copied().collect())
            .unwrap_or_default()
    }
}

pub fn data_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from(".local/share"));
    fm_core::paths::data_path(&base, "shortlist.json")
}

/// A missing or unreadable file is an empty shortlist; the next star writes a good one.
pub fn load_from(path: &Path) -> Shortlist {
    std::fs::read(path)
        .ok()
        .and_then(|contents| serde_json::from_slice(&contents).ok())
        .unwrap_or_default()
}

/// The file for an edit: missing is empty, a file that does not parse is an error.
pub fn try_load_from(path: &Path) -> Result<Shortlist, String> {
    crate::read_list(path)
}

pub fn save_to(path: &Path, shortlist: &Shortlist) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let serialized = serde_json::to_vec_pretty(shortlist)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serialized)?;
    std::fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_star_is_kept_per_career_and_survives_a_reload() {
        let folder = std::env::temp_dir().join(format!(
            "fm-scoutr-shortlist-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join("nested").join("shortlist.json");
        assert_eq!(load_from(&path), Shortlist::default());

        let mut shortlist = Shortlist::default();
        assert!(shortlist.toggle("Carlos Silva - Benfica", 42));
        assert!(shortlist.toggle("Carlos Silva - Benfica", 7));
        assert!(shortlist.toggle("Carlos Silva - Chelsea", 42));
        assert!(!shortlist.toggle("Carlos Silva - Benfica", 7));
        save_to(&path, &shortlist).expect("write the shortlist");
        assert!(!path.with_extension("json.tmp").exists());

        let loaded = load_from(&path);
        assert_eq!(loaded, shortlist);
        assert!(loaded.contains("Carlos Silva - Benfica", 42));
        assert!(!loaded.contains("Carlos Silva - Benfica", 7));
        assert!(loaded.contains("Carlos Silva - Chelsea", 42));
        assert!(!loaded.contains("Carlos Silva - Porto", 42));

        std::fs::write(&path, b"not json").expect("corrupt the file");
        assert_eq!(load_from(&path), Shortlist::default());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn add_and_remove_are_explicit_and_drop_an_empty_career() {
        let mut shortlist = Shortlist::default();
        assert!(shortlist.add("A", 1));
        assert!(!shortlist.add("A", 1));
        assert!(shortlist.add("B", 2));
        let careers: Vec<&str> = shortlist.careers().map(|(career, _)| career).collect();
        assert_eq!(careers, ["A", "B"]);
        assert!(shortlist.remove("A", 1));
        assert!(!shortlist.remove("A", 1));
        assert!(!shortlist.remove("C", 1));
        assert_eq!(shortlist.careers().count(), 1);
    }
}
