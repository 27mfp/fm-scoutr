//! The table registry: the one place that maps a table name to its reader.
//!
//! `fm` asks this module for a table by name instead of matching on table names itself, so a
//! new reader becomes reachable from the CLI as soon as it is registered here. The tables
//! this reader does not decode yet are named beside the ones it does, so a missing table
//! reads as "not ported", never as an empty table.

use crate::affiliates;
use crate::competition_rules;
use crate::competitions;
use crate::container::{Container, Result};
use crate::facilities;
use crate::finances;
use crate::info::SaveInfo;
use crate::names::CompetitionNames;
use crate::injuries;
use crate::job_vacancies;
use crate::league_tables;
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
use crate::ReadSession;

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
            TableRead {
                rows,
                summary,
            }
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
