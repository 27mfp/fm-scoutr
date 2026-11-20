//! The table registry: the one place that maps a table name to its reader.
//!
//! `fm` asks this module for a table by name instead of matching on table names itself, so a
//! new reader becomes reachable from the CLI as soon as it is registered here. The tables
//! this reader does not decode yet are named beside the ones it does, so a missing table
//! reads as "not ported", never as an empty table.

use crate::clubs;
use crate::competition_rules;
use crate::container::{Container, Result};
use crate::fixtures;
use crate::info::SaveInfo;
use crate::injuries;
use crate::league_tables;
use crate::player_matches;
use crate::players;
use crate::season;
use crate::staff;
use crate::stadiums;

/// The tables this reader decodes natively, in the order `fm tables` lists them.
pub const IMPLEMENTED: &[&str] = &[
    "clubs", "competition-rules", "contracts", "fixtures", "injuries", "injury-types",
    "league-tables", "player-match-stats", "player-season-history", "player-season-stats", "players", "staff",
    "stadiums", "suspensions",
];

/// The tables `fmsave` exports that this reader has not ported yet: the remainder of its
/// 32 export tables. A table leaves this list only by gaining a reader in [`read`].
pub const NOT_PORTED: &[&str] = &[
    "affiliates",
    "competitions",
    "facilities",
    "finances",
    "job-vacancies",
    "managed-clubs",
    "mentoring",
    "nations",
    "officials",
    "selections",
    "set-pieces",
    "sponsorships",
    "squad-planner",
    "staff-lists",
    "stages",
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
        "competition-rules" => competition_rules::read_table(container, info)?,
        "fixtures" => {
            let table = fixtures::read_table(container, info)?;
            TableRead {
                rows: table.json_lines(),
                summary: table.summary(),
            }
        }
        "league-tables" => league_tables::read_table(container, info)?,
        "injuries" => injuries::read_table(container, info)?,
        "injury-types" => injuries::read_types(container, info)?,
        "player-match-stats" => player_matches::read_table(container, info)?,
        "player-season-history" => season::read_history(container, info)?,
        "player-season-stats" => season::read_current(container, info)?,
        "players" | "contracts" | "suspensions" => {
            let table = players::read_table(container, info)?;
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
