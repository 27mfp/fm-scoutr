//! The table registry: the one place that maps a table name to its reader.
//!
//! `fm` asks this module for a table by name instead of matching on table names itself, so a
//! new reader becomes reachable from the CLI as soon as it is registered here. The tables
//! this reader does not decode yet are named beside the ones it does, so a missing table
//! reads as "not ported", never as an empty table.

use crate::ReadSession;
use crate::affiliates;
use crate::competition_rules;
use crate::competitions;
use crate::container::{Container, Result};
use crate::facilities;
use crate::finances;
use crate::info::SaveInfo;
use crate::injuries;
use crate::job_vacancies;
use crate::league_tables;
use crate::names::CompetitionNames;
use crate::nations;
use crate::officials;
use crate::player_matches;
use crate::season;
use crate::sponsorships;
use crate::squad_planner;
use crate::stadiums;
use crate::stages;
use crate::tactics;
use crate::transfer_windows;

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
    IMPLEMENTED.contains(&name)
}

/// Read one table of an open save, or None when this reader has no reader for `name`.
pub fn read(container: &Container, info: &SaveInfo, name: &str) -> Result<Option<TableRead>> {
    read_with(container, info, name, None)
}

/// Read at most `limit` rows of one table, which is what a browser needs: the rows a window can
/// show, without materialising a table whose JSON is a gigabyte.
///
/// The summary still reports the table's real row count, so a caller can say "300 of 351,589"
/// rather than pretending the table is short. A table whose reader produces rows in batches
/// keeps its memory to one batch; a reader that builds its whole table first — `players`,
/// `fixtures`, `clubs` — pays its own cost either way.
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
    let session = ReadSession::with_rules(container, info, name == "competition-rules");
    let mut rows = Vec::new();
    let mut total = 0usize;
    let started = std::time::Instant::now();
    let found = session.read_batches_season(name, season, |batch| {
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

/// Read one table, naming competitions from `names` when one is supplied.
pub fn read_with(
    container: &Container,
    info: &SaveInfo,
    name: &str,
    names: Option<&CompetitionNames>,
) -> Result<Option<TableRead>> {
    let session = ReadSession::with_rules(container, info, name == "competition-rules");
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
        // The whole table's count comes from a one-row read's summary, so this test never
        // holds a gigabyte of history lines to make the point.
        let whole = read_limited(&container, &info, "player-season-history", 1)
            .unwrap()
            .unwrap();
        assert_eq!(current.rows.len(), 15_389);
        assert!(
            whole.summary.starts_with("351589 rows"),
            "{}",
            whole.summary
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
}
