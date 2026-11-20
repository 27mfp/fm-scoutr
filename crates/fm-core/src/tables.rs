//! The table registry: the one place that maps a table name to its reader.
//!
//! `fm` asks this module for a table by name instead of matching on table names itself, so a
//! new reader becomes reachable from the CLI as soon as it is registered here. The tables
//! this reader does not decode yet are named beside the ones it does, so a missing table
//! reads as "not ported", never as an empty table.

use crate::competition_rules;
use crate::competitions;
use crate::container::{Container, Result};
use crate::facilities;
use crate::finances;
use crate::info::SaveInfo;
use crate::injuries;
use crate::league_tables;
use crate::nations;
use crate::player_matches;
use crate::season;
use crate::sponsorships;
use crate::staff;
use crate::stadiums;
use crate::stages;
use crate::ReadSession;

/// The tables this reader decodes natively, in the order `fm tables` lists them.
pub const IMPLEMENTED: &[&str] = &[
    "clubs",
    "competition-rules",
    "competitions",
    "contracts",
    "facilities",
    "finances",
    "fixtures",
    "injuries",
    "injury-types",
    "league-tables",
    "nations",
    "player-match-stats",
    "player-season-history",
    "player-season-stats",
    "players",
    "staff",
    "stages",
    "sponsorships",
    "stadiums",
    "suspensions",
];

/// The tables `fmsave` exports that this reader has not ported yet: the remainder of its
/// 32 export tables. A table leaves this list only by gaining a reader in [`read`].
pub const NOT_PORTED: &[&str] = &[
    "affiliates",
    "job-vacancies",
    "managed-clubs",
    "mentoring",
    "officials",
    "selections",
    "set-pieces",
    "squad-planner",
    "staff-lists",
    "tactics",
    "training",
    "transfer-windows",
];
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
    ReadSession::with_rules(container, info, name == "competition-rules").read(name)
}

pub(crate) fn read_from(session: &ReadSession<'_>, name: &str) -> Result<Option<TableRead>> {
    let read = match name {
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
        "league-tables" => league_tables::read_from(session)?,
        "nations" => {
            let table = nations::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "injuries" => injuries::read_from(session)?,
        "injury-types" => injuries::read_types(session.container, session.info)?,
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
        "sponsorships" => {
            let table = sponsorships::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "staff" => {
            let table = staff::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "stages" => stages::read_from(session)?,
        "stadiums" => {
            let table = stadiums::read_from(session)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(read))
}
