//! What a catalog command may leave out: the catalog itself, which defaults to the window's
//! (`fm_core::paths::catalog_path`), and a snapshot id, which may be `latest` (the newest
//! snapshot) or `previous` (the one before it in the same career).
//!
//! `fm catalog-players latest --club Benfica` is
//! `fm catalog-players ~/.local/share/fm-scoutr/catalog.sqlite3 <newest id> --club Benfica`.
//! The two commands that write a catalog, `import` and `catalog-prune`, always name it.

use std::path::Path;

use fm_store::{Catalog, Snapshot};

/// Commands whose arguments start `<catalog> <snapshot-id>`.
pub(super) const SNAPSHOT_COMMANDS: &[&str] = &[
    "catalog-tables",
    "catalog-table",
    "catalog-players",
    "search",
    "catalog-player",
    "catalog-player-compare",
    "catalog-player-history",
    "catalog-progression",
    "catalog-clubs",
    "catalog-club",
    "catalog-staff",
    "catalog-staff-member",
];

/// What to fill in before a command parses its arguments.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan {
    /// Put the default catalog in front of the arguments.
    pub(super) insert_catalog: bool,
    /// Positions, once the catalog is in place, that hold a snapshot id.
    pub(super) snapshot_positions: &'static [usize],
}

fn is_snapshot_word(text: &str) -> bool {
    text == "latest" || text == "previous" || text.parse::<i64>().is_ok()
}

/// The plan for one command line. The catalog counts as left out only when the first argument
/// is a snapshot id or keyword that names no file, so a catalog called `3` still opens.
pub(super) fn plan(command: &str, rest: &[String], exists: impl Fn(&str) -> bool) -> Option<Plan> {
    // A flag first means the catalog and the snapshot were both left out: the catalog defaults,
    // and the command's own parser then reports the missing snapshot with its usage.
    let first_is_snapshot = rest.first().is_some_and(|first| {
        (is_snapshot_word(first) || first.starts_with("--")) && !exists(first)
    });
    match command {
        "catalog" => Some(Plan {
            insert_catalog: rest.first().is_none_or(|first| first.starts_with("--")),
            snapshot_positions: &[],
        }),
        // The snapshot may be left out too: the browser then opens on a picker of them.
        "tui" if rest == ["--live"] => None,
        "tui" => Some(Plan {
            insert_catalog: rest.is_empty() || first_is_snapshot,
            snapshot_positions: &[1],
        }),
        "compare" => Some(Plan {
            insert_catalog: first_is_snapshot,
            snapshot_positions: &[1, 2],
        }),
        command if SNAPSHOT_COMMANDS.contains(&command) => Some(Plan {
            insert_catalog: first_is_snapshot,
            snapshot_positions: &[1],
        }),
        _ => None,
    }
}

/// The snapshot a keyword names, from the catalog's snapshots newest first.
pub(super) fn pick<'a>(word: &str, snapshots: &'a [Snapshot]) -> Result<&'a Snapshot, String> {
    let latest = snapshots
        .first()
        .ok_or("the catalog holds no snapshot yet; fm import adds one")?;
    match word {
        "latest" => Ok(latest),
        _ => snapshots
            .iter()
            .skip(1)
            .find(|snapshot| snapshot.save_name == latest.save_name)
            .ok_or_else(|| {
                format!(
                    "{:?} has only one snapshot, so there is no previous one",
                    latest.save_name
                )
            }),
    }
}

/// The arguments with the catalog and any `latest` / `previous` filled in. A snapshot a keyword
/// chose is named on stderr, so a run never reads a snapshot nobody saw it pick.
pub(super) fn fill(command: &str, mut rest: Vec<String>) -> Result<Vec<String>, String> {
    let Some(plan) = plan(command, &rest, |path| Path::new(path).exists()) else {
        return Ok(rest);
    };
    if plan.insert_catalog {
        rest.insert(
            0,
            fm_core::paths::catalog_path()
                .to_string_lossy()
                .into_owned(),
        );
    }
    let keyworded: Vec<usize> = plan
        .snapshot_positions
        .iter()
        .copied()
        .filter(|&at| {
            matches!(
                rest.get(at).map(String::as_str),
                Some("latest" | "previous")
            )
        })
        .collect();
    if keyworded.is_empty() {
        return Ok(rest);
    }
    let database = &rest[0];
    if !Path::new(database).exists() {
        return Err(format!("no catalog at {database}; fm import makes one"));
    }
    let snapshots = Catalog::open_read_only(database)
        .and_then(|catalog| catalog.snapshots())
        .map_err(|error| error.to_string())?;
    for at in keyworded {
        let snapshot = pick(&rest[at], &snapshots)?;
        note!(
            "{} is snapshot {} · {} · {}",
            rest[at],
            snapshot.id,
            snapshot.save_name,
            snapshot.game_date.as_deref().unwrap_or("no in-game date")
        );
        rest[at] = snapshot.id.to_string();
    }
    Ok(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn the_catalog_is_left_out_only_before_a_snapshot_that_names_no_file() {
        let planned = |command, values: &[&str]| plan(command, &args(values), none);
        assert!(
            planned("catalog-players", &["2", "--club", "x"])
                .unwrap()
                .insert_catalog
        );
        assert!(
            planned("catalog-players", &["latest"])
                .unwrap()
                .insert_catalog
        );
        assert!(
            !planned("catalog-players", &["c.sqlite3", "2"])
                .unwrap()
                .insert_catalog
        );
        assert!(
            planned("compare", &["previous", "latest"])
                .unwrap()
                .insert_catalog
        );
        assert!(planned("catalog", &[]).unwrap().insert_catalog);
        assert!(
            planned("catalog-players", &["--limit", "5"])
                .unwrap()
                .insert_catalog
        );
        assert!(planned("tui", &["--live"]).is_none());
        assert!(planned("tui", &[]).unwrap().insert_catalog);
        assert!(planned("tui", &["latest"]).unwrap().insert_catalog);
        assert!(!planned("tui", &["c.sqlite3"]).unwrap().insert_catalog);
        assert!(!planned("tui", &["c.sqlite3", "2"]).unwrap().insert_catalog);
        assert!(planned("catalog", &["--text"]).unwrap().insert_catalog);
        assert!(!planned("catalog", &["c.sqlite3"]).unwrap().insert_catalog);
        // A file named like an id is a catalog.
        let named_3 = plan("catalog-tables", &args(&["3", "3"]), |path| path == "3").unwrap();
        assert!(!named_3.insert_catalog);
    }

    #[test]
    fn writing_commands_always_name_their_catalog() {
        assert_eq!(plan("catalog-prune", &[], none), None);
        assert_eq!(plan("import", &args(&["a.fm"]), none), None);
        assert_eq!(plan("info", &args(&["2"]), none), None);
    }

    #[test]
    fn only_snapshot_positions_are_rewritten_never_uids() {
        let compare = plan("catalog-player-compare", &args(&["2", "7", "9"]), none).unwrap();
        assert_eq!(compare.snapshot_positions, &[1]);
        assert_eq!(
            plan("compare", &[], none).unwrap().snapshot_positions,
            &[1, 2]
        );
    }

    fn snapshot(id: i64, career: &str) -> Snapshot {
        Snapshot {
            id,
            source: String::new(),
            save_name: career.into(),
            game: String::new(),
            build: String::new(),
            game_date: None,
            size_bytes: 0,
            imported_at: String::new(),
        }
    }

    #[test]
    fn previous_is_the_snapshot_before_latest_in_the_same_career() {
        let snapshots = [snapshot(5, "A"), snapshot(4, "B"), snapshot(3, "A")];
        assert_eq!(pick("latest", &snapshots).unwrap().id, 5);
        assert_eq!(pick("previous", &snapshots).unwrap().id, 3);
        assert!(pick("previous", &snapshots[..2]).is_err());
        assert!(pick("latest", &[]).is_err());
    }
}
