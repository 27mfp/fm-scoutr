//! Per-career reader notes for players and clubs, kept outside the save under the data directory.
//!
//! Like the shortlist, notes belong to the reader rather than the save file: they are keyed by
//! career name, entity kind (`Player` or `Club`), and game uid so they survive re-imports and
//! snapshots of the same playthrough. Writes are atomic via temp-file + rename.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Whether a note is attached to a player or a club.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    Player,
    Club,
}

/// Per-career notes keyed by career name -> [`NoteKind`] -> game uid (`i64`) -> note text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notes {
    #[serde(default)]
    careers: BTreeMap<String, BTreeMap<NoteKind, BTreeMap<i64, String>>>,
}

impl Notes {
    /// Read the stored note for `(career, kind, uid)`, if one exists.
    pub fn get(&self, career: &str, kind: NoteKind, uid: i64) -> Option<&str> {
        self.careers
            .get(career)?
            .get(&kind)?
            .get(&uid)
            .map(String::as_str)
    }

    /// Store or update a note. Empty or whitespace-only text removes any existing note and prunes
    /// empty career/kind entries.
    pub fn set(&mut self, career: &str, kind: NoteKind, uid: i64, text: String) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            if let Some(by_kind) = self.careers.get_mut(career) {
                if let Some(entries) = by_kind.get_mut(&kind) {
                    entries.remove(&uid);
                    if entries.is_empty() {
                        by_kind.remove(&kind);
                    }
                }
                if by_kind.is_empty() {
                    self.careers.remove(career);
                }
            }
            return;
        }
        self.careers
            .entry(career.to_owned())
            .or_default()
            .entry(kind)
            .or_default()
            .insert(uid, trimmed.to_owned());
    }

    /// Every note of one career: players first, then clubs, each in uid order.
    pub fn entries(&self, career: &str) -> Vec<(NoteKind, i64, &str)> {
        self.careers
            .get(career)
            .into_iter()
            .flat_map(|by_kind| {
                by_kind.iter().flat_map(|(kind, notes)| {
                    notes
                        .iter()
                        .map(move |(uid, text)| (*kind, *uid, text.as_str()))
                })
            })
            .collect()
    }

    /// Every career with a note, in name order.
    pub fn careers(&self) -> impl Iterator<Item = &str> {
        self.careers.keys().map(String::as_str)
    }

    /// Total number of player and club notes saved for `career`.
    #[cfg(test)]
    pub fn count_for_career(&self, career: &str) -> usize {
        self.careers
            .get(career)
            .map(|by_kind| by_kind.values().map(BTreeMap::len).sum())
            .unwrap_or(0)
    }

    /// Load notes from `path`, falling back to empty notes if missing or unreadable.
    #[cfg(test)]
    pub fn load_from(path: &Path) -> Self {
        load_from(path)
    }

    /// Atomically persist these notes to `path`.
    #[cfg(test)]
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        save_to(path, self)
    }
}

pub fn data_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from(".local/share"));
    fm_core::paths::data_path(&base, "notes.json")
}

/// A missing or unreadable file is an empty notes store; the next edit writes a fresh file.
pub fn load_from(path: &Path) -> Notes {
    std::fs::read(path)
        .ok()
        .and_then(|contents| serde_json::from_slice(&contents).ok())
        .unwrap_or_default()
}

/// The file for an edit: missing is empty, a file that does not parse is an error.
pub fn try_load_from(path: &Path) -> Result<Notes, String> {
    crate::read_list(path)
}

pub fn save_to(path: &Path, notes: &Notes) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let serialized = serde_json::to_vec_pretty(notes)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serialized)?;
    std::fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_scoped_by_career_and_kind_and_survive_reload() {
        let folder = std::env::temp_dir().join(format!(
            "fm-scoutr-notes-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join("nested").join("notes.json");
        assert_eq!(load_from(&path), Notes::default());

        let mut notes = Notes::default();
        notes.set(
            "Benfica 2026",
            NoteKind::Player,
            42,
            String::from("  Release clause 25M  "),
        );
        notes.set(
            "Benfica 2026",
            NoteKind::Club,
            42,
            String::from("Good loan partner"),
        );
        notes.set(
            "Porto 2026",
            NoteKind::Player,
            42,
            String::from("Rival target"),
        );

        assert_eq!(
            notes.get("Benfica 2026", NoteKind::Player, 42),
            Some("Release clause 25M")
        );
        assert_eq!(
            notes.get("Benfica 2026", NoteKind::Club, 42),
            Some("Good loan partner")
        );
        assert_eq!(
            notes.get("Porto 2026", NoteKind::Player, 42),
            Some("Rival target")
        );
        assert_eq!(notes.count_for_career("Benfica 2026"), 2);
        assert_eq!(notes.count_for_career("Porto 2026"), 1);
        assert_eq!(notes.count_for_career("Sporting 2026"), 0);

        save_to(&path, &notes).expect("write notes");
        assert!(!path.with_extension("json.tmp").exists());
        let reloaded = Notes::load_from(&path);
        assert_eq!(reloaded, notes);

        // Whitespace-only or empty text deletes the note and prunes empty maps.
        notes.set(
            "Benfica 2026",
            NoteKind::Player,
            42,
            String::from("   \n\t "),
        );
        assert_eq!(notes.get("Benfica 2026", NoteKind::Player, 42), None);
        assert_eq!(notes.count_for_career("Benfica 2026"), 1);

        notes.set("Benfica 2026", NoteKind::Club, 42, String::new());
        assert_eq!(notes.count_for_career("Benfica 2026"), 0);
        assert!(!notes.careers.contains_key("Benfica 2026"));

        notes.save_to(&path).expect("save updated notes");
        assert_eq!(load_from(&path), notes);

        std::fs::write(&path, b"not json").expect("corrupt notes file");
        assert_eq!(load_from(&path), Notes::default());

        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn entries_list_players_then_clubs_in_uid_order() {
        let mut notes = Notes::default();
        notes.set("A", NoteKind::Club, 5, "club".into());
        notes.set("A", NoteKind::Player, 9, "nine".into());
        notes.set("A", NoteKind::Player, 2, "two".into());
        notes.set("B", NoteKind::Player, 1, "other".into());
        assert_eq!(
            notes.entries("A"),
            vec![
                (NoteKind::Player, 2, "two"),
                (NoteKind::Player, 9, "nine"),
                (NoteKind::Club, 5, "club"),
            ]
        );
        assert!(notes.entries("C").is_empty());
        assert_eq!(notes.careers().collect::<Vec<_>>(), ["A", "B"]);
    }
}
