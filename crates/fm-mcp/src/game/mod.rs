//! The game bridge backend: the transport to the FmAgent plugin, and the flows composed in Rust over
//! its primitives (ADR 0011).

pub(crate) mod advice;
pub mod bridge;
pub(crate) mod career;
pub(crate) mod club;
pub(crate) mod feedback;
pub(crate) mod internationals;
mod label_ids;
pub(crate) mod labels;
pub(crate) mod lineup;
pub(crate) mod match_day;
pub(crate) mod opposition;
pub(crate) mod player_actions;
pub(crate) mod preferences;
pub(crate) mod profile;
pub(crate) mod recruitment;
pub(crate) mod registration;
pub(crate) mod roles;
pub(crate) mod save_load;
pub(crate) mod scouting;
pub(crate) mod secondary_tabs;
pub(crate) mod set_piece_priorities;
pub(crate) mod set_piece_routines;
pub(crate) mod staff;
pub(crate) mod tactic_effectiveness;
pub(crate) mod tactics;
pub(crate) mod tactics_advice;
pub(crate) mod team_sheet;
pub(crate) mod training;
pub(crate) mod transferroom;
pub(crate) mod ui;
pub(crate) mod youth;
