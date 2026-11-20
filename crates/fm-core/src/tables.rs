//! The table registry: the one place that maps a table name to its reader.
//!
//! `fm` asks this module for a table by name instead of matching on table names itself, so a
//! new reader becomes reachable from the CLI as soon as it is registered here. The tables
//! this reader does not decode yet are named beside the ones it does, so a missing table
//! reads as "not ported", never as an empty table.

use crate::clubs;
use crate::container::{Container, Result};
use crate::fixtures;
use crate::info::SaveInfo;
use crate::players;
use crate::staff;
use crate::stadiums;

/// The tables this reader decodes natively, in the order `fm tables` lists them.
pub const IMPLEMENTED: &[&str] = &["clubs", "fixtures", "players", "staff", "stadiums"];

/// The tables `fmsave` exports that this reader has not ported yet: the remainder of its
/// 32 export tables. A table leaves this list only by gaining a reader in [`read`].
pub const NOT_PORTED: &[&str] = &[
    "affiliates",
    "competition-rules",
    "competitions",
    "contracts",
    "facilities",
    "finances",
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
    "selections",
    "set-pieces",
    "sponsorships",
    "squad-planner",
    "staff-lists",
    "stages",
    "suspensions",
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
    let read = match name {
        "clubs" => {
            let table = clubs::read_table(container, info)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "fixtures" => {
            let table = fixtures::read_table(container, info)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "players" => {
            let table = players::read_table(container, info)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "staff" => {
            let table = staff::read_table(container, info)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "stadiums" => {
            let table = stadiums::read_table(container, info)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(read))
}
