//! The table registry: the one place that maps a table name to its reader.
//!
//! `fm` asks this module for a table by name instead of matching on table names itself, so a
//! new reader becomes reachable from the CLI as soon as it is registered here. The tables
//! this reader does not decode yet are named beside the ones it does, so a missing table
//! reads as "not ported", never as an empty table.
//!
//! Every decoder is a child module; the registry itself holds the names, the dispatch and the
//! shared row/column types.

pub mod affiliates;
pub mod clubs;
pub mod competition_rules;
pub(crate) mod competitions;
pub mod contracts;
pub mod facilities;
pub mod finances;
pub mod fixtures;
pub mod injuries;
pub mod job_vacancies;
pub mod league_tables;
pub mod managed_clubs;
pub mod nations;
pub mod officials;
pub(crate) mod persons;
pub mod player_matches;
pub mod players;
pub mod season;
pub(crate) mod session;
pub mod sponsorships;
pub mod squad_planner;
pub mod stadiums;
pub mod staff;
pub(crate) mod stages;
pub mod suspensions;
mod table_id;
pub mod tactics;
pub mod training;
pub mod transfer_windows;

pub use table_id::{Projection, TableId};

use crate::ReadSession;
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::names::CompetitionNames;

/// The tables this reader decodes natively, in the order `fm tables` lists them.
pub const IMPLEMENTED: &[&str] = &[
    "affiliates",
    "clubs",
    "competition-rules",
    "competitions",
    "contracts",
    "facilities",
    "finances",
    "fixtures",
    "injuries",
    "injury-types",
    "job-vacancies",
    "league-tables",
    "managed-clubs",
    "mentoring",
    "nations",
    "officials",
    "player-match-stats",
    "player-season-history",
    "player-season-stats",
    "players",
    "selections",
    "set-pieces",
    "staff",
    "staff-lists",
    "stages",
    "sponsorships",
    "squad-planner",
    "stadiums",
    "suspensions",
    "tactics",
    "training",
    "transfer-windows",
];

/// The tables `fmsave` exports that this reader has not ported yet: the remainder of its
/// 32 export tables. A table leaves this list only by gaining a reader in [`read`].
pub const NOT_PORTED: &[&str] = &[];
/// What one table read produced.
pub struct TableRead {
    /// One JSON object per line, in the shape `fmsave.export.record_to_dict(record,
    /// json_ready=True)` produces.
    pub rows: Vec<String>,
    /// One informational line for stderr: the row count and each stage's time.
    pub summary: String,
}

/// Whether this reader decodes `name` natively.
pub fn is_implemented(name: &str) -> bool {
    TableId::from_name(name).is_some_and(TableId::is_ported)
}

/// Read one table of an open save, or None when this reader has no reader for `name`.
pub fn read(container: &Container, info: &SaveInfo, name: &str) -> Result<Option<TableRead>> {
    read_with(container, info, name, None)
}

/// Read at most `limit` rows of one table, which is what a browser needs: the rows a window can
/// show, without materialising a table whose JSON is a gigabyte.
///
/// The season tables stop building rows once the limit is reached, so their summary counts what
/// was decoded — `300 rows decoded` for a three-hundred-row read, not the table's 351,589. A
/// reader that builds its whole table first — `players`, `fixtures`, `clubs` — pays its own cost
/// either way and still reports the whole row count.
pub fn read_limited(
    container: &Container,
    info: &SaveInfo,
    name: &str,
    limit: usize,
) -> Result<Option<TableRead>> {
    read_filtered(container, info, name, None, limit)
}

/// Read one table narrowed before anything is written out: `season` keeps only that season's
/// rows, which is what makes the history table usable in a window.
///
/// `player-season-history` is the only table that carries a season — the current season's
/// statistics are that season by construction, and the other thirty tables hold no seasons at
/// all — so a caller that passes one for another table gets every row and should not have asked.
/// The CLI refuses the combination rather than letting it look like it worked.
pub fn read_filtered(
    container: &Container,
    info: &SaveInfo,
    name: &str,
    season: Option<u16>,
    limit: usize,
) -> Result<Option<TableRead>> {
    if limit == 0 {
        return Ok(None);
    }
    let needs_rules = TableId::from_name(name).is_some_and(TableId::needs_rules);
    let session = ReadSession::with_rules(container, info, needs_rules);
    let mut rows = Vec::new();
    let mut total = 0usize;
    let started = std::time::Instant::now();
    let limited = (limit != usize::MAX).then_some(limit);
    let found = session.read_batches_season(name, season, limited, |batch| {
        total += batch.json.len();
        if rows.len() < limit {
            let room = limit - rows.len();
            rows.extend(batch.json.iter().take(room).cloned());
        }
        Ok::<(), crate::Error>(())
    })?;
    if !found {
        return Ok(None);
    }
    let mut summary = format!(
        "{total} rows decoded in {:.2} s",
        started.elapsed().as_secs_f64()
    );
    if let (Some(season), true) = (season, name == "player-season-history") {
        summary.push_str(&format!("; season {season} only"));
    }
    if total > rows.len() {
        summary.push_str(&format!("; the first {} of them kept", rows.len()));
    }
    Ok(Some(TableRead { rows, summary }))
}

/// The seasons one table holds, newest first, without building a row of it.
///
/// `player-season-history` is the only table whose rows carry a season, so it is the only table
/// this answers: the current season's statistics are that season by construction, and the other
/// thirty tables hold no seasons at all. Anything else — including a name this reader does not
/// decode — is an empty list, which is how a picker learns it has nothing to offer.
///
/// This is the history table's archive read with the line building left out: one pass over the
/// archive's units for the year each one holds, where the table's own read also decodes every
/// row and writes its JSON.
pub fn seasons(container: &Container, info: &SaveInfo, name: &str) -> Result<Vec<u16>> {
    if !TableId::from_name(name).is_some_and(TableId::carries_season) {
        return Ok(Vec::new());
    }
    let layout = match info.game.as_str() {
        "FM26" => &crate::layouts::fm26::SEASON_HISTORY,
        "FM27" => &crate::layouts::fm27::SEASON_HISTORY,
        game => {
            return Err(Error::Corrupt(format!(
                "{game} has no season statistics layout"
            )));
        }
    };
    let archive = container.section("player_stats_hist_dt")?;
    let body = archive.strip_prefix(layout.archive_header).ok_or_else(|| {
        Error::Corrupt(String::from(
            "season history: the archive header did not match",
        ))
    })?;
    let units = body.chunks_exact(layout.unit_bytes as usize);
    if !units.remainder().is_empty() {
        return Err(Error::Corrupt(String::from(
            "season history: the archive is not aligned to whole units",
        )));
    }
    // A unit holds its season at the offset the history read takes it from; a unit too short to
    // hold one cannot have passed the alignment above, so a missing year is skipped rather than
    // ending the pass.
    let mut years = std::collections::BTreeSet::new();
    for unit in units {
        if let Some(year) = crate::bytes::u16_at(unit, 11) {
            years.insert(year);
        }
    }
    Ok(years.into_iter().rev().collect())
}

/// Read one table, naming competitions from `names` when one is supplied.
pub fn read_with(
    container: &Container,
    info: &SaveInfo,
    name: &str,
    names: Option<&CompetitionNames>,
) -> Result<Option<TableRead>> {
    let needs_rules = TableId::from_name(name).is_some_and(TableId::needs_rules);
    let session = ReadSession::with_rules(container, info, needs_rules);
    let session = match names {
        Some(names) => session.with_competition_names(names),
        None => session,
    };
    session.read(name)
}

pub(crate) fn read_from(session: &ReadSession<'_>, name: &str) -> Result<Option<TableRead>> {
    let read = match name {
        "affiliates" => {
            let table = affiliates::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "clubs" => {
            let table = session.clubs()?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(session.game_db()?.elapsed_ms),
            }
        }
        "competition-rules" => competition_rules::read_from(session)?,
        "competitions" => competitions::read_from(session)?,
        "facilities" => {
            let table = facilities::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "finances" => {
            let table = finances::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "fixtures" => {
            let table = &session.calendar()?.table;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "injuries" => injuries::read_from(session)?,
        "injury-types" => injuries::read_types(session.container, session.info)?,
        "job-vacancies" => {
            let table = job_vacancies::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "league-tables" => league_tables::read_from(session)?,
        "managed-clubs" => {
            let table = session.managed_clubs()?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "mentoring" => {
            let table = session.training()?;
            TableRead {
                rows: table.mentoring_json_lines(),
                summary: table.mentoring_summary(),
            }
        }
        "nations" => {
            let table = nations::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "officials" => officials::read_from(session)?,
        "player-match-stats" => player_matches::read_from(session)?,
        "player-season-history" => season::read_history_from(session)?,
        "player-season-stats" => season::read_current_from(session)?,
        "players" | "contracts" | "suspensions" => {
            let table = &session.players()?.table;
            let rows = match name {
                "contracts" => table.contract_json_lines(),
                "suspensions" => table.suspension_json_lines(),
                _ => table.json_lines(),
            };
            let summary = if name == "players" {
                table.summary()
            } else {
                format!("{} {name} from {}", rows.len(), table.summary())
            };
            TableRead { rows, summary }
        }
        "selections" => tactics::read_selections(session)?,
        "set-pieces" => tactics::read_set_pieces(session)?,
        "sponsorships" => {
            let table = sponsorships::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "staff" => {
            let table = session.staff()?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "staff-lists" => {
            let table = session.staff()?;
            TableRead {
                rows: table.staff_list_json_lines(),
                summary: table.staff_list_summary(),
            }
        }
        "squad-planner" => squad_planner::read_from(session)?,
        "stages" => stages::read_from(session)?,
        "stadiums" => {
            let table = stadiums::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "tactics" => tactics::read_tactics(session)?,
        "training" => {
            let table = session.training()?;
            TableRead {
                rows: table.training_json_lines(),
                summary: table.training_summary(),
            }
        }
        "transfer-windows" => {
            let table = transfer_windows::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(read))
}

#[cfg(test)]
mod limited_tests {
    use super::*;

    /// The machine's live save, when it has one: a browser reads a real table, and a machine
    /// without saves skips this rather than failing.
    fn real_save() -> Option<std::path::PathBuf> {
        let scout = std::env::var_os("FM27_SCOUT")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| std::path::PathBuf::from(home).join("Games/FM27-test/scout"))
            })?;
        let path = scout.join("state/current.fm");
        path.is_file().then_some(path)
    }

    #[test]
    fn a_limited_read_keeps_the_limit_and_reports_the_whole_table() {
        let Some(path) = real_save() else {
            return;
        };
        let container = Container::open(&path).unwrap();
        let info = SaveInfo::read(&container).unwrap();
        let table = read_limited(&container, &info, "players", 12)
            .unwrap()
            .unwrap();
        assert_eq!(table.rows.len(), 12);
        assert!(
            table.summary.starts_with("77205 rows"),
            "the summary lost the table's real count: {}",
            table.summary
        );
        // The whole-table readers cannot stop at the limit, so the summary must still say rows
        // were dropped; only the season readers stop building at it.
        assert!(
            table.summary.contains("; the first 12 of them kept"),
            "the summary hid that rows were dropped: {}",
            table.summary
        );
        // The rows are the table's first ones, in reader order, not a sample.
        let whole = read(&container, &info, "players").unwrap().unwrap();
        assert_eq!(table.rows, whole.rows[..12]);
    }

    #[test]
    fn a_table_with_no_reader_is_not_a_short_table() {
        let Some(path) = real_save() else {
            return;
        };
        let container = Container::open(&path).unwrap();
        let info = SaveInfo::read(&container).unwrap();
        assert!(
            read_limited(&container, &info, "no-such-table", 5)
                .unwrap()
                .is_none()
        );
        assert!(
            read_limited(&container, &info, "players", 0)
                .unwrap()
                .is_none()
        );
    }
}

#[cfg(test)]
mod season_tests {
    use super::*;

    fn real_save() -> Option<std::path::PathBuf> {
        let scout = std::env::var_os("FM27_SCOUT")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| std::path::PathBuf::from(home).join("Games/FM27-test/scout"))
            })?;
        let path = scout.join("state/current.fm");
        path.is_file().then_some(path)
    }

    #[test]
    fn a_season_narrows_the_history_table_to_that_season() {
        let Some(path) = real_save() else {
            return;
        };
        let container = Container::open(&path).unwrap();
        let info = SaveInfo::read(&container).unwrap();
        let current = read_filtered(
            &container,
            &info,
            "player-season-history",
            Some(2028),
            usize::MAX,
        )
        .unwrap()
        .unwrap();
        // The whole table's 351,589 rows are never held here: a limited read builds only the
        // rows it was asked for, and the differential harness checks the unlimited read.
        let first = read_limited(&container, &info, "player-season-history", 1)
            .unwrap()
            .unwrap();
        assert_eq!(current.rows.len(), 15_389);
        assert_eq!(first.rows.len(), 1);
        assert!(
            first.summary.starts_with("1 rows decoded"),
            "{}",
            first.summary
        );
        assert!(
            current.summary.contains("season 2028 only"),
            "{}",
            current.summary
        );
        // Every kept row is that season's, and the kept rows are the whole season's.
        for row in current.rows.iter().take(50) {
            assert!(row.contains("\"season_year\":2028"), "{row}");
        }
    }

    #[test]
    fn a_season_on_a_table_that_has_none_is_every_row_and_says_so() {
        let Some(path) = real_save() else {
            return;
        };
        let container = Container::open(&path).unwrap();
        let info = SaveInfo::read(&container).unwrap();
        let table = read_filtered(&container, &info, "players", Some(2028), 3)
            .unwrap()
            .unwrap();
        assert_eq!(table.rows.len(), 3);
        assert!(!table.summary.contains("season"), "{}", table.summary);
    }

    #[test]
    fn a_limited_history_read_builds_only_the_rows_it_was_asked_for() {
        let Some(path) = real_save() else {
            return;
        };
        let container = Container::open(&path).unwrap();
        let info = SaveInfo::read(&container).unwrap();
        let table = read_filtered(&container, &info, "player-season-history", None, 3)
            .unwrap()
            .unwrap();
        assert_eq!(table.rows.len(), 3);
        // The summary names what this read built, not the table's 351,589 rows: past the limit
        // the walk stops, so the count of decoded rows is the limit.
        assert!(
            table.summary.starts_with("3 rows decoded"),
            "the summary did not name the rows it built: {}",
            table.summary
        );
        // Nothing was dropped: the walk stopped at the limit, so the suffix the whole-table
        // readers add would be a lie here.
        assert!(
            !table.summary.contains("of them kept"),
            "the summary claimed rows were dropped: {}",
            table.summary
        );
    }

    #[test]
    fn a_table_that_holds_no_season_has_none_to_offer() {
        let Some(path) = real_save() else {
            return;
        };
        let container = Container::open(&path).unwrap();
        let info = SaveInfo::read(&container).unwrap();
        // The current season's statistics are that season by construction, and the rest of the
        // tables have no season column at all.
        for name in ["players", "clubs", "player-season-stats", "no-such-table"] {
            let years = seasons(&container, &info, name).unwrap();
            assert!(years.is_empty(), "{name} offered the season {years:?}");
        }
    }

    #[test]
    fn the_seasons_the_history_table_holds_are_listed_newest_first() {
        let Some(path) = real_save() else {
            return;
        };
        let container = Container::open(&path).unwrap();
        let info = SaveInfo::read(&container).unwrap();
        let years = seasons(&container, &info, "player-season-history").unwrap();
        assert_eq!(years, [2028, 2027, 2026, 2025]);
        assert!(
            years.windows(2).all(|pair| pair[0] > pair[1]),
            "the seasons are not newest first: {years:?}"
        );
        // A season the walk names is one the filtered read answers with rows.
        let table = read_filtered(
            &container,
            &info,
            "player-season-history",
            Some(years[1]),
            5,
        )
        .unwrap()
        .unwrap();
        assert_eq!(table.rows.len(), 5);
        assert!(
            table.summary.contains("season 2027 only"),
            "{}",
            table.summary
        );
    }
}
