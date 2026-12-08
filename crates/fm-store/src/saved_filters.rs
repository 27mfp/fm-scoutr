//! Saved filters: a Players filter combination kept under a name, to apply again later.
//!
//! A saved filter is the text of the filter inputs as the reader typed it, plus the My club only,
//! Shortlist only and same-gender toggles; it is not tied to a career, because "under-21 strikers" means the
//! same thing in every save. Only fields holding text are stored, keyed by field name, so a field
//! added later reads as empty in an older file. The file is replaced atomically.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The filter inputs' names, in the order the window's inputs list them.
pub const FIELDS: [&str; 13] = [
    "search",
    "club",
    "position",
    "ca_min",
    "ca_max",
    "pa_min",
    "pa_max",
    "age_min",
    "age_max",
    "wage_max",
    "contract_before",
    "value_max",
    "familiarity_min",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFilter {
    pub name: String,
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    #[serde(default)]
    pub my_club: bool,
    #[serde(default)]
    pub shortlist: bool,
    /// The Men only / Women only toggle. A file written before it existed reads as on, the
    /// window's default.
    #[serde(default = "same_gender_default")]
    pub same_gender: bool,
}

fn same_gender_default() -> bool {
    true
}

impl SavedFilter {
    /// Keep the inputs' text, in [`FIELDS`] order, without the empty ones.
    pub fn new(name: &str, texts: &[String; 13], my_club: bool, shortlist: bool) -> Self {
        let fields = FIELDS
            .iter()
            .zip(texts)
            .filter(|(_, text)| !text.trim().is_empty())
            .map(|(field, text)| ((*field).to_owned(), text.clone()))
            .collect();
        Self {
            name: name.trim().to_owned(),
            fields,
            my_club,
            shortlist,
            same_gender: true,
        }
    }

    /// The inputs' text to restore, in [`FIELDS`] order; a field it does not hold is cleared.
    pub fn texts(&self) -> [String; 13] {
        FIELDS.map(|field| self.fields.get(field).cloned().unwrap_or_default())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFilters {
    #[serde(default)]
    pub filters: Vec<SavedFilter>,
}

impl SavedFilters {
    /// Save under the filter's name. A name already used is replaced where it stands, so the
    /// list keeps the order the reader built it in.
    pub fn save(&mut self, filter: SavedFilter) {
        match self
            .filters
            .iter_mut()
            .find(|saved| saved.name == filter.name)
        {
            Some(saved) => *saved = filter,
            None => self.filters.push(filter),
        }
    }

    pub fn remove(&mut self, name: &str) {
        self.filters.retain(|saved| saved.name != name);
    }

    pub fn get(&self, name: &str) -> Option<&SavedFilter> {
        self.filters.iter().find(|saved| saved.name == name)
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    fm_core::paths::config_path(&base, "saved-filters.json")
}

/// A missing or unreadable file is an empty list.
pub fn load_from(path: &Path) -> SavedFilters {
    std::fs::read(path)
        .ok()
        .and_then(|contents| serde_json::from_slice(&contents).ok())
        .unwrap_or_default()
}

/// The file for an edit: missing is empty, a file that does not parse is an error.
pub fn try_load_from(path: &Path) -> Result<SavedFilters, String> {
    crate::read_list(path)
}

pub fn save_to(path: &Path, filters: &SavedFilters) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let serialized = serde_json::to_vec_pretty(filters)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serialized)?;
    std::fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(pairs: &[(usize, &str)]) -> [String; 13] {
        let mut texts: [String; 13] = Default::default();
        for (index, text) in pairs {
            texts[*index] = (*text).to_owned();
        }
        texts
    }

    #[test]
    fn a_saved_filter_keeps_only_the_fields_holding_text_and_survives_a_reload() {
        let folder = std::env::temp_dir().join(format!(
            "fm-scoutr-saved-filters-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join("saved-filters.json");
        assert_eq!(load_from(&path), SavedFilters::default());

        let strikers = SavedFilter::new(
            "  Young strikers ",
            &texts(&[(2, "ST"), (8, "21")]),
            false,
            true,
        );
        assert_eq!(strikers.name, "Young strikers");
        assert_eq!(strikers.fields.len(), 2);
        assert_eq!(strikers.texts()[2], "ST");
        assert_eq!(strikers.texts()[8], "21");
        assert_eq!(strikers.texts()[0], "");

        let mut saved = SavedFilters::default();
        saved.save(strikers);
        saved.save(SavedFilter::new("Mine", &texts(&[]), true, false));
        // The same name replaces in place.
        saved.save(SavedFilter::new(
            "Young strikers",
            &texts(&[(2, "ST")]),
            false,
            false,
        ));
        assert_eq!(saved.filters.len(), 2);
        assert_eq!(saved.filters[0].name, "Young strikers");
        assert!(!saved.filters[0].shortlist);
        save_to(&path, &saved).expect("write the saved filters");
        assert!(!path.with_extension("json.tmp").exists());
        assert_eq!(load_from(&path), saved);

        // A file written before the same-gender toggle existed reads it as on.
        let old: SavedFilter =
            serde_json::from_str(r#"{"name":"Old","my_club":true}"#).expect("an older filter");
        assert!(old.same_gender);

        saved.remove("Mine");
        assert!(saved.get("Mine").is_none());
        assert!(saved.get("Young strikers").is_some());

        // A file written before a field existed reads that field as empty.
        std::fs::write(
            &path,
            br#"{"filters":[{"name":"Old","fields":{"club":"Porto"}}]}"#,
        )
        .expect("write an older file");
        let old = load_from(&path);
        assert_eq!(old.filters[0].texts()[1], "Porto");
        assert!(!old.filters[0].my_club);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
