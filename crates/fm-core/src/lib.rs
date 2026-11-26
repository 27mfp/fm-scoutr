//! Read Football Manager save containers and records natively.
//!
//! The container layer is layout-free: it maps a save, parses the trailer directory and
//! decompresses named sections. Layouts decide what the bytes mean, and they differ per
//! build, so they live beside the decoders rather than in the container.

pub mod affiliates;
pub mod backup;
mod bytes;
pub mod clubs;
pub mod competition_rules;
mod competitions;
pub mod container;
pub mod contracts;
pub mod facilities;
pub mod finances;
pub mod fixtures;
pub mod info;
pub mod injuries;
pub mod job_vacancies;
mod json;
pub use json::json_string;
pub mod layouts;
pub mod league_tables;
pub mod managed_clubs;
pub mod names;
pub mod nations;
pub mod officials;
pub mod patch;
pub mod paths;
mod persons;
pub mod player_matches;
pub mod players;
mod read_session;
pub mod rewrite;
pub mod scan;
pub mod season;
pub mod sponsorships;
pub mod squad_planner;
pub mod stadiums;
pub mod staff;
mod stages;
pub mod suspensions;
pub mod tables;
pub mod tactics;
mod tagged;
pub mod training;
pub mod transfer_windows;

pub use container::{Container, DirectoryEntry, Error, Result};
pub use info::{Date, SaveInfo};
pub use read_session::{ColumnValue, ReadSession, RowBatch};
