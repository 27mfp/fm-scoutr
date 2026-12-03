//! What the window shows for a nation.
//!
//! **No save holds a nation name**, so by default a nation field holds the nation's position in
//! the save's own `nations` table. If a two-column `database_id,name` CSV exists at `$FM_SCOUTR_NATIONS`
//! or in the app's data directory (`nations.csv`), Clubs and staff/club profiles resolve ids through the snapshot nation table;
//! otherwise it shows the numeric id with a tooltip explaining why.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;

use fm_core::paths;

/// Why a nation shows as a number, for a tooltip beside it.
pub(crate) const UNNAMED: &str = "The save stores no nation names. This is the nation's position \
     in the save's own nations table, the same number every table in this save uses for it. \
     Names appear when a nation name map is available.";

/// A nation as a view shows it: its text and the note that explains it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NationLabel {
    pub text: String,
    pub note: &'static str,
}

static NATION_MAP: OnceLock<HashMap<i64, String>> = OnceLock::new();

fn nation_map() -> &'static HashMap<i64, String> {
    NATION_MAP.get_or_init(|| {
        let path = choose_path(
            paths::env_override("FM_SCOUTR_NATIONS", "FM_SCOUT_NATIONS"),
            std::env::var_os("XDG_DATA_HOME"),
            std::env::var_os("HOME"),
        );
        path.and_then(|p| std::fs::read_to_string(p).ok())
            .map(|text| parse_csv(&text))
            .unwrap_or_default()
    })
}

fn choose_path(
    override_path: Option<OsString>,
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = override_path {
        let p = PathBuf::from(path);
        return p.is_file().then_some(p);
    }
    let data = xdg_data_home
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".local/share")))?;
    let path = paths::data_path(&data, "nations.csv");
    path.is_file().then_some(path)
}

/// Parse a simple two-column `database_id,name` CSV (skipping blank lines, `#` comments and header rows).
pub(crate) fn parse_csv(text: &str) -> HashMap<i64, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((id_str, name_str)) = trimmed.split_once(',') else {
            continue;
        };
        let Ok(id) = id_str.trim().parse::<i64>() else {
            continue;
        };
        let name = name_str.trim().trim_matches('"').trim();
        if !name.is_empty() {
            map.insert(id, name.to_string());
        }
    }
    map
}

/// Resolve a nation id using a supplied map, falling back to the raw id.
pub(crate) fn label_with_map(nation_id: Option<i64>, map: &HashMap<i64, String>) -> NationLabel {
    match nation_id {
        None => NationLabel {
            text: String::from("—"),
            note: UNNAMED,
        },
        Some(id) => {
            if let Some(name) = map.get(&id) {
                NationLabel {
                    text: name.clone(),
                    note: "",
                }
            } else {
                NationLabel {
                    text: id.to_string(),
                    note: UNNAMED,
                }
            }
        }
    }
}

/// The label for a nation field: its mapped name when `nations.csv` names it, else the id, or a
/// dash where the save records none.
pub(crate) fn label(nation_id: Option<i64>) -> NationLabel {
    label_with_map(nation_id, &HashMap::new())
}

/// The note for a column header that holds a nation, if it does.
pub(crate) fn column_note(header: &str) -> Option<&'static str> {
    matches!(header, "Nation" | "Nation id").then_some(
        "Nation names use the selected snapshot's nation table. Unmapped nations keep their save-local id.")
}

/// Resolve save-local nation ids through this snapshot's database ids before naming them.
/// Missing nation tables/maps keep ids; no other snapshot's positions are reused.
pub(crate) fn for_snapshot(
    catalog: &fm_store::Catalog,
    save_id: i64,
) -> fm_store::Result<HashMap<i64, String>> {
    if nation_map().is_empty()
        || !catalog
            .table_counts(save_id)?
            .iter()
            .any(|(name, _)| name == "nations")
    {
        return Ok(HashMap::new());
    }
    let rows = catalog.table_rows(save_id, "nations", 0, u32::MAX)?;
    Ok(join_names(&rows, nation_map()))
}

fn join_names(rows: &[String], names: &HashMap<i64, String>) -> HashMap<i64, String> {
    rows.iter()
        .filter_map(|row| {
            let value: serde_json::Value = serde_json::from_str(row).ok()?;
            let id = value["nation_id"].as_i64()?;
            let db = value["database_id"].as_i64()?;
            Some((id, names.get(&db)?.clone()))
        })
        .collect()
}

/// Resolve nation fields for display without changing the catalog's archived JSON.
pub(crate) fn profile_json(json: String, names: &HashMap<i64, String>) -> String {
    if names.is_empty() {
        return json;
    }
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&json) else {
        return json;
    };
    fn walk(value: &mut serde_json::Value, names: &HashMap<i64, String>) {
        match value {
            serde_json::Value::Object(object) => {
                for (key, value) in object {
                    if matches!(key.as_str(), "nation_id" | "fa_nation_id") {
                        if let Some(name) = value.as_i64().and_then(|id| names.get(&id)) {
                            *value = serde_json::Value::String(name.clone());
                        }
                    } else {
                        walk(value, names);
                    }
                }
            }
            serde_json::Value::Array(items) => {
                for value in items {
                    walk(value, names);
                }
            }
            _ => {}
        }
    }
    walk(&mut value, names);
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nation_names_follow_each_snapshots_database_ids() {
        let names = parse_csv("database_id,name\n100,Portugal\n200,Spain\n");
        let a = join_names(&[r#"{"nation_id":1,"database_id":100}"#.into()], &names);
        let b = join_names(&[r#"{"nation_id":1,"database_id":200}"#.into()], &names);
        assert_eq!(a[&1], "Portugal");
        assert_eq!(b[&1], "Spain");
        let json = profile_json(
            r#"{"nation_id":1,"staff":[{"nation_id":1}],"fa_nation_id":9}"#.into(),
            &a,
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["nation_id"], "Portugal");
        assert_eq!(value["staff"][0]["nation_id"], "Portugal");
        assert_eq!(value["fa_nation_id"], 9);
    }

    #[test]
    fn a_nation_shows_its_id_and_says_why() {
        let empty = HashMap::new();
        assert_eq!(label_with_map(Some(42), &empty).text, "42");
        assert_eq!(label_with_map(None, &empty).text, "—");
        assert_eq!(label_with_map(Some(42), &empty).note, UNNAMED);
        assert!(column_note("Nation id").is_some());
        assert_eq!(column_note("Reputation"), None);
    }

    #[test]
    fn parses_nations_csv_and_resolves_names() {
        let map = parse_csv("nation_id,name\n# comment\n42,Portugal\n10,\"United States\"\n");
        let pt = label_with_map(Some(42), &map);
        assert_eq!(pt.text, "Portugal");
        assert_eq!(pt.note, "");
        let us = label_with_map(Some(10), &map);
        assert_eq!(us.text, "United States");
        let unknown = label_with_map(Some(99), &map);
        assert_eq!(unknown.text, "99");
        assert_eq!(unknown.note, UNNAMED);
    }
}
