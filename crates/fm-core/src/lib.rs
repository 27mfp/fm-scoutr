//! Read Football Manager save containers and records natively.
//!
//! The modules are grouped by layer. `save` opens a file and reads its bytes, `tables` decodes
//! the records inside it, and `edit` writes a verified copy. The root re-exports keep the flat
//! paths (`fm_core::players`, `fm_core::container`) that the other crates import, so the grouping
//! is a navigation aid rather than a second public surface.
//!
//! Layouts decide what bytes mean, and they differ per build; they are read while a save is
//! opened, so they live in `save` rather than in the container.

pub mod backup;
pub mod edit;
pub mod names;
pub mod newgen;
pub mod paths;
pub mod save;
pub mod saves;
pub mod tables;

pub use edit::{patch, rewrite};
pub(crate) use save::{bytes, json, tagged};
pub use save::{container, info, layouts, scan};
pub use tables::{
    affiliates, clubs, competition_rules, contracts, facilities, finances, fixtures, injuries,
    job_vacancies, league_tables, managed_clubs, nations, officials, player_matches, players,
    season, sponsorships, squad_planner, stadiums, staff, suspensions, tactics, training,
    transfer_windows,
};
pub(crate) use tables::{competitions, persons, stages};

pub use save::container::{Container, DirectoryEntry, Error, Result};
pub use save::file::SaveFile;
pub use save::info::{Date, SaveInfo};
pub use save::json_string;
pub use tables::session::{ColumnValue, ReadSession, RowBatch};
pub use tables::{Projection, TableId};
