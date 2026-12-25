//! The tool registry: one entry per tool, and the one place that says what it is, which backend
//! answers it, whether it only reads, and how to run it.
//!
//! Names carry the backend as a prefix: `save_*` is the save reader, `game_*` the game bridge,
//! `desktop_*` the desktop fallback, and `server_status` spans them. The input schemas are in
//! [`schema`]; the work is in the per-domain modules beside this one. Every call is checked against
//! its input schema before it runs, and every answer goes through [`crate::reply::render`].

use std::sync::OnceLock;

use serde_json::{Value, json};

use crate::WireProtocol;
use crate::fog::{self, FogOfWar};
use crate::game::advice;
use crate::game::agent;
use crate::game::career;
use crate::game::club as game_club;
use crate::game::competitions;
use crate::game::dof;
use crate::game::feedback;
use crate::game::intermediaries;
use crate::game::lineup;
use crate::game::match_day;
use crate::game::opposition;
use crate::game::player_actions;
use crate::game::profile;
use crate::game::recruitment;
use crate::game::registration;
use crate::game::reserve;
use crate::game::roles;
use crate::game::save_load;
use crate::game::scout_fixture;
use crate::game::scouting;
use crate::game::search_filter;
use crate::game::set_piece_priorities;
use crate::game::set_piece_routines;
use crate::game::tactic_effectiveness;
use crate::game::tactics;
use crate::game::tactics_advice;
use crate::game::team_sheet;
use crate::game::training;
use crate::game::transferroom;
use crate::game::youth;
use crate::reply::{self, Backend, ToolResult};
use crate::validate;

mod bridge;
mod game;
mod newgen;
mod offline;
mod saves;
mod schema;
mod screen;
mod squad;
mod status;
pub(crate) use status::status as server_status_with;
mod transfers;

/// What the server says about a tool before it is called, and how it runs.
pub struct Tool {
    pub name: &'static str,
    /// A short display name, because a client shows tools by title when it has one.
    pub title: &'static str,
    /// The backend that answers it.
    pub backend: Backend,
    /// Whether the tool only reads. A writing tool is never advertised as read-only.
    pub read_only: bool,
    /// Whether the tool changes something a replay cannot undo.
    pub destructive: bool,
    /// The handler, given arguments that already fit the input schema.
    pub run: fn(&Value) -> ToolResult,
}

/// Every tool this server advertises, in the order the registry lists them.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "server_status",
        title: "Server status",
        backend: Backend::None,
        read_only: true,
        destructive: false,
        run: status::run,
    },
    Tool {
        name: "server_fog_of_war_set",
        title: "Set fog of war",
        backend: Backend::None,
        read_only: false,
        destructive: false,
        run: status::set_fog_of_war,
    },
    Tool {
        name: "game_launch",
        title: "Launch game",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::game_launch,
    },
    Tool {
        name: "game_state",
        title: "Game state",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::game_state,
    },
    Tool {
        name: "game_load_career",
        title: "Load career",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::load_career,
    },
    Tool {
        name: "game_manager_profile_create",
        title: "Create manager profile",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: profile::create,
    },
    Tool {
        name: "game_new_career",
        title: "Start new career",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: profile::new_career,
    },
    Tool {
        name: "game_new_career_advanced",
        title: "Configure advanced career setup",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: profile::new_career_advanced,
    },
    Tool {
        name: "game_new_career_club",
        title: "Choose new career club",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: profile::choose_club,
    },
    Tool {
        name: "game_new_career_begin",
        title: "Begin new career",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: profile::begin,
    },
    Tool {
        name: "game_continue",
        title: "Continue game",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::game_continue,
    },
    Tool {
        name: "game_advance",
        title: "Advance game",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: career::advance,
    },
    Tool {
        name: "game_inbox_open_action",
        title: "Open message action",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: career::inbox_open_action,
    },
    Tool {
        name: "game_inbox_view",
        title: "View message",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: advice::inbox_view,
    },
    Tool {
        name: "game_advice_apply",
        title: "Apply staff advice",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: advice::advice_apply,
    },
    Tool {
        name: "game_recruitment_read",
        title: "Read recruitment and scout reports",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: recruitment::recruitment_read,
    },
    Tool {
        name: "game_scouting_read",
        title: "Read scouting and focuses",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: scouting::scouting_read,
    },
    Tool {
        name: "game_scouting_focus_manage",
        title: "Create, complete or staff a recruitment focus",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: scouting::scouting_focus_manage,
    },
    Tool {
        name: "game_scouting_manage",
        title: "Set the scouting range or scout priorities",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: scouting::scouting_manage,
    },
    Tool {
        name: "game_shortlist_read",
        title: "Read shortlist",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: scouting::shortlist_read,
    },
    Tool {
        name: "game_shortlist_manage",
        title: "Add, move or remove player on shortlists",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: scouting::shortlist_manage,
    },
    Tool {
        name: "game_agent_offers_read",
        title: "Read live agent and intermediary offers",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: scouting::agent_offers_read,
    },
    Tool {
        name: "game_agent_offers_manage",
        title: "Dismiss one or all agent offers",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: scouting::agent_offers_manage,
    },
    Tool {
        name: "game_player_search",
        title: "Search live player database",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: scouting::player_search,
    },
    Tool {
        name: "game_player_search_filter",
        title: "Save, load, reset or delete a Player database filter",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: search_filter::player_search_filter,
    },
    Tool {
        name: "game_transferroom_read",
        title: "Read TransferRoom opportunities and requirements",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: transferroom::transferroom_read,
    },
    Tool {
        name: "game_dof_target_manage",
        title: "Read or manage Director of Football transfer targets and contract delegation",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: dof::dof_target_manage,
    },
    Tool {
        name: "game_intermediary_manage",
        title: "List or hire intermediaries to sell a squad player",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: intermediaries::intermediary_manage,
    },
    Tool {
        name: "game_transferroom_manage",
        title: "Create, edit or delete TransferRoom In requirements",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: transferroom::transferroom_manage,
    },
    Tool {
        name: "game_scout_reports_read",
        title: "Read scout player recommendations",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: transferroom::scout_reports_read,
    },
    Tool {
        name: "game_loans_read",
        title: "Read squad loans and loan suggestions",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: feedback::loans_read,
    },
    Tool {
        name: "game_feedback_read",
        title: "Read board and supporters feedback",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: feedback::feedback_read,
    },
    Tool {
        name: "game_squad_planner_read",
        title: "Read live squad planner",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: scouting::squad_planner_read,
    },
    Tool {
        name: "game_squad_planner_edit",
        title: "Edit live squad planner",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: scouting::squad_planner_edit,
    },
    Tool {
        name: "game_player_read",
        title: "Read a player's report",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: recruitment::player_read,
    },
    Tool {
        name: "game_transfer_offer",
        title: "Make a transfer offer",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: recruitment::transfer_offer,
    },
    Tool {
        name: "game_transfer_offer_withdraw",
        title: "Withdraw an outgoing transfer offer",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: player_actions::transfer_offer_withdraw,
    },
    Tool {
        name: "game_loan_recall",
        title: "Recall a player from loan",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: player_actions::loan_recall,
    },
    Tool {
        name: "game_player_release",
        title: "Release a player now",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: player_actions::player_release,
    },
    Tool {
        name: "game_clause_activate",
        title: "Use a contract extension or buy-back clause",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: player_actions::clause_activate,
    },
    Tool {
        name: "game_player_offer_to_clubs",
        title: "Offer one of your players to other clubs",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: recruitment::offer_to_clubs,
    },
    Tool {
        name: "game_contract_negotiate",
        title: "Negotiate the open contract",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: recruitment::contract_negotiate,
    },
    Tool {
        name: "game_transfer_status",
        title: "Set a player's transfer status",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: recruitment::transfer_status,
    },
    Tool {
        name: "game_trade_offer",
        title: "Answer an offer for a player",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: recruitment::trade_offer,
    },
    Tool {
        name: "game_meeting",
        title: "Hold team meeting",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: career::meeting,
    },
    Tool {
        name: "game_job_interview",
        title: "Attend or reject club job interview",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: career::job_interview,
    },
    Tool {
        name: "game_tactics_advice_read",
        title: "Read tactics Conselho advice cards",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: tactics_advice::tactics_advice_read,
    },
    Tool {
        name: "game_tactics_advice_apply",
        title: "Apply tactics Conselho suggested XI or staff advice",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: tactics_advice::tactics_advice_apply,
    },
    Tool {
        name: "game_match_rules_read",
        title: "Read matchday competition squad rules",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: tactics_advice::match_rules_read,
    },
    Tool {
        name: "game_tactic_create",
        title: "Create tactic",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: career::tactic_create,
    },
    Tool {
        name: "game_tactic_choose",
        title: "Choose active tactic",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: tactics::tactic_choose,
    },
    Tool {
        name: "game_team_instructions_read",
        title: "Read team instructions",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: tactics::team_instructions_read,
    },
    Tool {
        name: "game_team_instructions_set",
        title: "Set team instruction",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: tactics::team_instructions_set,
    },
    Tool {
        name: "game_opposition_instructions_read",
        title: "Read opposition instructions",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: tactics::opposition_instructions_read,
    },
    Tool {
        name: "game_opposition_instructions_set",
        title: "Set opposition instruction",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: tactics::opposition_instructions_set,
    },
    Tool {
        name: "game_set_pieces_setup",
        title: "Set up set pieces",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: career::set_pieces_setup,
    },
    Tool {
        name: "game_set_pieces_manage",
        title: "Read or customize set pieces",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: tactics::set_pieces_manage,
    },
    Tool {
        name: "game_penalties_manage",
        title: "Read, add or reorder penalty takers",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: tactics::penalties_manage,
    },
    Tool {
        name: "game_set_piece_takers_manage",
        title: "Read, add or reorder set piece takers",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: tactics::set_piece_takers_manage,
    },
    Tool {
        name: "game_match_play",
        title: "Play match day",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: match_day::play,
    },
    Tool {
        name: "game_team_talk",
        title: "Read or deliver team talk",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: match_day::team_talk,
    },
    Tool {
        name: "game_match_sub",
        title: "Read lineup or make live substitution",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: match_day::match_sub,
    },
    Tool {
        name: "game_match_tactics",
        title: "Read or change live match tactics",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: match_day::match_tactics,
    },
    Tool {
        name: "game_press_conference",
        title: "Attend and answer a press conference",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: match_day::press_conference,
    },
    Tool {
        name: "game_save",
        title: "Save game",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: save_load::save_game,
    },
    Tool {
        name: "game_save_as",
        title: "Save game as",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: save_load::save_as,
    },
    Tool {
        name: "game_load_save",
        title: "Load named save",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: save_load::load_save,
    },
    Tool {
        name: "game_open_panel",
        title: "Open game panel",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::open_panel,
    },
    Tool {
        name: "game_inbox_list",
        title: "Read inbox",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::inbox_list,
    },
    Tool {
        name: "game_inbox_read",
        title: "Read message",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game::inbox_read,
    },
    Tool {
        name: "game_inbox_options",
        title: "Message responses",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::inbox_options,
    },
    Tool {
        name: "game_inbox_respond",
        title: "Reply to message",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: bridge::inbox_respond,
    },
    Tool {
        name: "game_lineup_read",
        title: "Read lineup",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::lineup_read,
    },
    Tool {
        name: "game_lineup_set",
        title: "Set lineup slot",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: lineup::lineup_set,
    },
    Tool {
        name: "game_lineup_clear",
        title: "Clear lineup slot",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: lineup::lineup_clear,
    },
    Tool {
        name: "game_quick_pick",
        title: "Quick pick",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: lineup::quick_pick,
    },
    Tool {
        name: "game_roles_read",
        title: "Read tactical roles",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: roles::roles_read,
    },
    Tool {
        name: "game_tactic_effectiveness_read",
        title: "Read tactic effectiveness and role fit",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: tactic_effectiveness::tactic_effectiveness_read,
    },
    Tool {
        name: "game_role_set",
        title: "Set tactical role",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: roles::role_set,
    },
    Tool {
        name: "game_player_instructions_read",
        title: "Read player instructions",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: roles::player_instructions_read,
    },
    Tool {
        name: "game_player_instructions_set",
        title: "Set player instructions",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: roles::player_instructions_set,
    },
    Tool {
        name: "game_team_sheet",
        title: "Read team sheet",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: team_sheet::team_sheet,
    },
    Tool {
        name: "game_squad_register",
        title: "Register players",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: registration::squad_register,
    },
    Tool {
        name: "game_squad_numbers_set",
        title: "Set squad numbers",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: registration::squad_numbers_set,
    },
    Tool {
        name: "game_tactics_set",
        title: "Set tactics",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::tactics_set,
    },
    Tool {
        name: "game_people",
        title: "Read bound people",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::people,
    },
    Tool {
        name: "game_club_values",
        title: "Club values",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::club_values,
    },
    Tool {
        name: "game_board_requests",
        title: "Board requests",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::board_requests,
    },
    Tool {
        name: "game_club_vision_read",
        title: "Read club vision",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::club_vision_read,
    },
    Tool {
        name: "game_club_vision_negotiate",
        title: "Negotiate club vision with the board",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::club_vision_negotiate,
    },
    Tool {
        name: "game_season_expectations_set",
        title: "Read and set season expectations in inbox",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::season_expectations_set,
    },
    Tool {
        name: "game_squad_bonuses_set",
        title: "Read and set collective squad win bonuses in inbox",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::squad_bonuses_set,
    },
    Tool {
        name: "game_finances_read",
        title: "Read live club finances",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::finances_read,
    },
    Tool {
        name: "game_club_facilities_read",
        title: "Read club facilities and affiliates",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::club_facilities_read,
    },
    Tool {
        name: "game_board_request_make",
        title: "List or submit a board request",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::board_request_make,
    },
    Tool {
        name: "game_budget_adjust",
        title: "Adjust club budget",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::budget_adjust,
    },
    Tool {
        name: "game_mls_read",
        title: "Read MLS league rules and draft or waiver data",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::mls::read,
    },
    Tool {
        name: "game_mls_salary_cap_adjust",
        title: "Buy down an MLS player's salary cap impact",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::mls::salary_cap_adjust,
    },
    Tool {
        name: "game_mls_draft",
        title: "Read and run MLS draft room actions",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::mls::draft_manage,
    },
    Tool {
        name: "game_mls_contract_budget",
        title: "Apply an MLS GAM or TAM contract budget adjustment",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::mls::contract_budget_adjust,
    },
    Tool {
        name: "game_mls_waiver_claim",
        title: "Claim an MLS player from the waiver list",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::mls::waiver_claim,
    },
    Tool {
        name: "game_newgen_flags",
        title: "Read bound NewGen flags",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::newgen_flags::newgen_flags,
    },
    Tool {
        name: "game_work_permit_read",
        title: "Read visible work permit details",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::recruitment_evidence::permit,
    },
    Tool {
        name: "game_trial_read",
        title: "Read visible trial status",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::recruitment_evidence::trial,
    },
    Tool {
        name: "game_trial_manage",
        title: "Offer, end or withdraw a player's trial",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::player_actions::trial_manage,
    },
    Tool {
        name: "game_expiring_contracts_read",
        title: "Find visible expiring contracts by league",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::recruitment_evidence::expiring,
    },
    Tool {
        name: "game_shortlists_list",
        title: "Read selectable named shortlists",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::recruitment_evidence::lists,
    },
    Tool {
        name: "game_shortlist_select",
        title: "Select a named shortlist",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::recruitment_evidence::select,
    },
    Tool {
        name: "game_shortlists_manage",
        title: "Create, clear or delete a named shortlist",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: crate::game::recruitment_evidence::manage_lists,
    },
    Tool {
        name: "game_opponent_report_read",
        title: "Read the visible opponent report",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::report_sections::opponent,
    },
    Tool {
        name: "game_finances_projection_read",
        title: "Read annual financial projections and debt",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::report_sections::finances,
    },
    Tool {
        name: "game_affiliates_manage",
        title: "List or manage club affiliations",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: crate::game::club_actions::affiliates,
    },
    Tool {
        name: "game_playable_leagues_manage",
        title: "List playable leagues or add one",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::club_actions::leagues,
    },
    Tool {
        name: "game_player_follow",
        title: "Follow or unfollow the displayed player",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::club_actions::follow,
    },
    Tool {
        name: "game_national_pool_read",
        title: "Read the national pool or squad",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::national::pool,
    },
    Tool {
        name: "game_national_squad_manage",
        title: "Manage national call-ups",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: crate::game::national::manage,
    },
    Tool {
        name: "game_inbox_mark",
        title: "Mark one inbox message",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::inbox_flags::run,
    },
    Tool {
        name: "game_tactic_slot_manage",
        title: "Manage a tactic slot",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: crate::game::tactic_library::slot,
    },
    Tool {
        name: "game_team_selection_preset",
        title: "Manage team-selection presets",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::tactic_library::preset,
    },
    Tool {
        name: "game_staff_adverts_manage",
        title: "Manage active staff adverts",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: crate::game::adverts::run,
    },
    Tool {
        name: "game_cup_draw",
        title: "Manage a cup draw",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: crate::game::cup_draw::run,
    },
    Tool {
        name: "game_staff_read",
        title: "Read managed club staff",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::staff::staff_read,
    },
    Tool {
        name: "game_staff_search",
        title: "Search the live staff database",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::staff::staff_search,
    },
    Tool {
        name: "game_preferences_read",
        title: "Read client preferences",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::preferences::preferences_read,
    },
    Tool {
        name: "game_preferences_set",
        title: "Set client preferences",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::preferences::preferences_set,
    },
    Tool {
        name: "game_staff_responsibilities_read",
        title: "Read staff responsibilities",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::staff_responsibilities_read,
    },
    Tool {
        name: "game_staff_responsibilities_set",
        title: "Toggle staff responsibility",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::staff_responsibilities_set,
    },
    Tool {
        name: "game_staff_responsibility_assign",
        title: "Give a responsibility to a staff member",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::staff_responsibility_assign,
    },
    Tool {
        name: "game_staff_advert_place",
        title: "Place a staff job advert",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::staff_advert_place,
    },
    Tool {
        name: "game_staff_advert_applicants",
        title: "Review staff advert applicants",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::advert_applicants::run,
    },
    Tool {
        name: "game_staff_dismiss",
        title: "Dismiss or mutually terminate staff",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: game_club::staff_dismiss,
    },
    Tool {
        name: "game_staff_hire",
        title: "Approach and negotiate with staff",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::staff_hire,
    },
    Tool {
        name: "game_squad_dynamics_read",
        title: "Read squad dynamics",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::squad_dynamics_read,
    },
    Tool {
        name: "game_player_talk",
        title: "Talk to a squad player",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::player_talk,
    },
    Tool {
        name: "game_agent_interact",
        title: "Interact with a player's agent (availability, market interest, contract talks)",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: agent::agent_interact,
    },
    Tool {
        name: "game_player_action",
        title: "Read or run a player's actions menu",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: player_actions::player_action,
    },
    Tool {
        name: "game_scout_team",
        title: "Scout a team or batch of players",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: player_actions::scout_team,
    },
    Tool {
        name: "game_scout_fixture",
        title: "Scout the next fixture",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: scout_fixture::scout_fixture,
    },
    Tool {
        name: "game_youth_candidates_read",
        title: "Read the youth intake",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: youth::youth_candidates_read,
    },
    Tool {
        name: "game_reserve_teams_list",
        title: "List reserve, B-team, U21 and U18 squads",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: reserve::reserve_teams_list,
    },
    Tool {
        name: "game_reserve_team_read",
        title: "Read a reserve, B-team, U21 or U18 squad, training, dynamics or fixtures",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: reserve::reserve_team_read,
    },
    Tool {
        name: "game_opposition_report_read",
        title: "Read the opposition report",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: opposition::opposition_report_read,
    },
    Tool {
        name: "game_data_hub_read",
        title: "Read the Data Hub",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: opposition::data_hub_read,
    },
    Tool {
        name: "game_set_piece_routine",
        title: "Read or edit a set-piece routine",
        backend: Backend::GameBridge,
        read_only: false,
        // `remove` deletes a routine and accepts the game's confirmation.
        destructive: true,
        run: set_piece_routines::set_piece_routine,
    },
    Tool {
        name: "game_set_piece_priorities",
        title: "Rank the squad for set-piece categories",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: set_piece_priorities::set_piece_priorities,
    },
    Tool {
        name: "game_squad_move_player",
        title: "Move player between squads or affiliates",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::squad_move_player,
    },
    Tool {
        name: "game_match_report_read",
        title: "Read past match report",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: match_day::match_report_read,
    },
    Tool {
        name: "game_match_stats_read",
        title: "Read live match stats",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: match_day::match_stats_read,
    },
    Tool {
        name: "game_match_shout",
        title: "Deliver touchline shout",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: match_day::match_shout,
    },
    Tool {
        name: "game_captains_manage",
        title: "Read or set club captains",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::captains_manage,
    },
    Tool {
        name: "game_medical_read",
        title: "Read medical centre",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::medical_read,
    },
    Tool {
        name: "game_medical_manage",
        title: "Manage player medical and rest actions",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::medical_manage,
    },
    Tool {
        name: "game_standings_read",
        title: "Read league standings",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::standings_read,
    },
    Tool {
        name: "game_competitions_list",
        title: "List active club competitions and IDs",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: competitions::competitions_list,
    },
    Tool {
        name: "game_competition_read",
        title: "Read live competition overview, stages, fixtures, rules, stats or awards",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: competitions::competition_read,
    },
    Tool {
        name: "game_supporters_read",
        title: "Read club supporters",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::supporters_read,
    },
    Tool {
        name: "game_promises_read",
        title: "Read manager promises",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::promises_read,
    },
    Tool {
        name: "game_internationals_read",
        title: "Read international call-ups",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: crate::game::internationals::internationals_read,
    },
    Tool {
        name: "game_internationals_manage",
        title: "Set international participation restrictions",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: crate::game::internationals::internationals_manage,
    },
    Tool {
        name: "game_discipline_read",
        title: "Read squad discipline",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::discipline_read,
    },
    Tool {
        name: "game_discipline_manage",
        title: "Manage code of conduct or sanction player",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: game_club::discipline_manage,
    },
    Tool {
        name: "game_holiday_go",
        title: "Go on holiday",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::holiday_go,
    },
    Tool {
        name: "game_job_market_read",
        title: "Read manager job market",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::job_market_read,
    },
    Tool {
        name: "game_job_apply",
        title: "Apply for a job or declare interest",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: game_club::job_apply,
    },
    Tool {
        name: "game_career_manage",
        title: "Read contract or manage career",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: game_club::career_manage,
    },
    Tool {
        name: "game_transfer_activity_read",
        title: "Read transfer activity",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::transfer_activity_read,
    },
    Tool {
        name: "game_transfer_clauses_read",
        title: "Read transfer clauses",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::transfer_clauses_read,
    },
    Tool {
        name: "game_transfer_history_read",
        title: "Read transfer history",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: game_club::transfer_history_read,
    },
    Tool {
        name: "game_friendly_arrange",
        title: "Arrange friendly match",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: game_club::friendly_arrange,
    },
    Tool {
        name: "game_friendly_cancel",
        title: "Cancel scheduled friendly",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: true,
        run: game_club::friendly_cancel,
    },
    Tool {
        name: "game_training_intensity_read",
        title: "Read training intensity",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: training::training_intensity_read,
    },
    Tool {
        name: "game_training_intensity_set",
        title: "Set training intensity",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: training::training_intensity_set,
    },
    Tool {
        name: "game_training_schedule_set",
        title: "Read or edit training schedule",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: training::training_schedule_set,
    },
    Tool {
        name: "game_training_schedule_manage",
        title: "Manage full weekly training schedules",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: training::training_schedule_manage,
    },
    Tool {
        name: "game_mentoring_manage",
        title: "Manage mentoring groups",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: training::mentoring_manage,
    },
    Tool {
        name: "game_mentoring_group_set",
        title: "Set a mentoring group's players",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: training::mentoring_group_set,
    },
    Tool {
        name: "game_individual_training_read",
        title: "Read individual training",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: training::individual_training_read,
    },
    Tool {
        name: "game_individual_training_set",
        title: "Set individual training",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: training::individual_training_set,
    },
    Tool {
        name: "game_training_coaches_manage",
        title: "Manage training coach assignments",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: training::training_coaches_manage,
    },
    Tool {
        name: "game_player_training_manage",
        title: "Manage player position, traits, rest and courses",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: training::player_training_manage,
    },
    Tool {
        name: "game_event_log",
        title: "Game event log",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::event_log,
    },
    Tool {
        name: "game_ui_tree",
        title: "Game UI tree",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::ui_tree,
    },
    Tool {
        name: "game_ui_find",
        title: "Find UI elements",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::ui_find,
    },
    Tool {
        name: "game_ui_press",
        title: "Press UI element",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::ui_press,
    },
    Tool {
        name: "game_ui_hover",
        title: "Hover UI element",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::ui_hover,
    },
    Tool {
        name: "game_ui_pointer",
        title: "Pointer click or drag on UI element",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::ui_pointer,
    },
    Tool {
        name: "game_ui_set_value",
        title: "Set UI value",
        backend: Backend::GameBridge,
        read_only: false,
        destructive: false,
        run: bridge::ui_set_value,
    },
    Tool {
        name: "game_debug_reference_fields",
        title: "Reference fields",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::reference_fields,
    },
    Tool {
        name: "game_debug_inbox_fields",
        title: "Inspect inbox fields",
        backend: Backend::GameBridge,
        read_only: true,
        destructive: false,
        run: bridge::inbox_fields,
    },
    Tool {
        name: "save_list",
        title: "List saves",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: saves::list,
    },
    Tool {
        name: "save_squad_list",
        title: "List squad",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: squad::list,
    },
    Tool {
        name: "save_squad_analyze",
        title: "Analyse squad",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: squad::analyze,
    },
    Tool {
        name: "save_tactics_read",
        title: "Read stored tactics",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::tactics,
    },
    Tool {
        name: "save_next_match",
        title: "Next match",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::save_next_match,
    },
    Tool {
        name: "save_finances_read",
        title: "Read finances",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::finances,
    },
    Tool {
        name: "save_transfers_search",
        title: "Search transfers",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: transfers::search,
    },
    Tool {
        name: "save_squad_planner_read",
        title: "Read squad planner",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::squad_planner,
    },
    Tool {
        name: "save_training_read",
        title: "Read training and mentoring",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::training,
    },
    Tool {
        name: "save_facilities_read",
        title: "Read facilities and affiliates",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::facilities,
    },
    Tool {
        name: "save_staff_list",
        title: "List club staff",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::staff_list,
    },
    Tool {
        name: "save_youth_and_loans_list",
        title: "List youth, reserves and loans",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::youth_and_loans,
    },
    Tool {
        name: "save_staff_search",
        title: "Search staff",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::staff_search,
    },
    Tool {
        name: "save_competition_rankings",
        title: "Rank competition players by season stat",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::competition_rankings,
    },
    Tool {
        name: "save_match_depth_read",
        title: "Read per-player match depth and substitutions",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: game::match_depth,
    },
    Tool {
        name: "save_tables_list",
        title: "List native save tables",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: offline::tables,
    },
    Tool {
        name: "save_table_read",
        title: "Read a save table",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: offline::table_read,
    },
    Tool {
        name: "save_catalog_list",
        title: "List snapshots",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: offline::catalog_list,
    },
    Tool {
        name: "save_catalog_import",
        title: "Import a snapshot",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: false,
        run: offline::catalog_import,
    },
    Tool {
        name: "save_catalog_tables",
        title: "List snapshot tables",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: offline::catalog_tables,
    },
    Tool {
        name: "save_catalog_table_read",
        title: "Read a snapshot table",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: offline::catalog_read,
    },
    Tool {
        name: "save_catalog_compare",
        title: "Compare snapshots",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: offline::catalog_compare,
    },
    Tool {
        name: "save_backup_list",
        title: "List save backups",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: offline::backup_list,
    },
    Tool {
        name: "save_backup_create",
        title: "Create a save backup",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: true,
        run: offline::backup_create,
    },
    Tool {
        name: "save_backup_restore",
        title: "Restore a save backup",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: true,
        run: offline::backup_restore,
    },
    Tool {
        name: "save_presets_list",
        title: "List writable fields and presets",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: offline::presets,
    },
    Tool {
        name: "save_patch",
        title: "Patch player fields and staff name references",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: false,
        run: offline::patch_fields,
    },
    Tool {
        name: "save_bulk",
        title: "Apply a player preset",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: false,
        run: offline::patch_bulk,
    },
    Tool {
        name: "save_undo",
        title: "Undo a save patch",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: false,
        run: offline::patch_undo,
    },
    Tool {
        name: "save_newgen_scan",
        title: "Scan verified NewGens",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: newgen::scan,
    },
    Tool {
        name: "save_newgen_roster",
        title: "Build a NewGen roster from live flags",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: false,
        run: newgen::roster,
    },
    Tool {
        name: "save_newgen_list",
        title: "List verified NewGen portraits",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: newgen::list,
    },
    Tool {
        name: "save_newgen_facepack_import",
        title: "Index a NewGen facepack",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: false,
        run: newgen::facepack_import,
    },
    Tool {
        name: "save_newgen_facepack_status",
        title: "Inspect NewGen coverage",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: newgen::facepack_status,
    },
    Tool {
        name: "save_newgen_assign",
        title: "Choose a NewGen portrait",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: true,
        run: newgen::assign,
    },
    Tool {
        name: "save_newgen_assign_all",
        title: "Assign NewGen portraits",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: false,
        run: newgen::assign_all,
    },
    Tool {
        name: "save_newgen_sync",
        title: "Publish NewGen graphics",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: true,
        run: newgen::sync,
    },
    Tool {
        name: "save_newgen_preview",
        title: "Preview NewGen graphics",
        backend: Backend::SaveReader,
        read_only: true,
        destructive: false,
        run: newgen::preview,
    },
    Tool {
        name: "save_newgen_restore",
        title: "Restore NewGen graphics",
        backend: Backend::SaveReader,
        read_only: false,
        destructive: true,
        run: newgen::restore,
    },
    Tool {
        name: "desktop_window_list",
        title: "List windows",
        backend: Backend::DesktopFallback,
        read_only: true,
        destructive: false,
        run: screen::windows,
    },
    Tool {
        name: "desktop_capture",
        title: "Capture window",
        backend: Backend::DesktopFallback,
        read_only: true,
        destructive: false,
        run: screen::capture,
    },
    Tool {
        name: "desktop_click",
        title: "Click",
        backend: Backend::DesktopFallback,
        read_only: false,
        destructive: false,
        run: screen::click,
    },
    Tool {
        name: "desktop_key",
        title: "Press key",
        backend: Backend::DesktopFallback,
        read_only: false,
        destructive: false,
        run: screen::key,
    },
    Tool {
        name: "desktop_type",
        title: "Type text",
        backend: Backend::DesktopFallback,
        read_only: false,
        destructive: false,
        run: screen::type_text,
    },
];

/// The entry for `name`, or `None` when this server does not advertise it.
pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// The legacy catalog, also used by the desktop engine.
pub fn describe() -> Vec<Value> {
    describe_for(WireProtocol::Legacy).to_vec()
}

pub(crate) fn describe_for(protocol: WireProtocol) -> &'static [Value] {
    static LEGACY: OnceLock<Vec<Value>> = OnceLock::new();
    static MODERN: OnceLock<Vec<Value>> = OnceLock::new();
    let legacy = LEGACY.get_or_init(build_descriptions);
    match protocol {
        WireProtocol::Legacy => legacy,
        WireProtocol::Modern => MODERN.get_or_init(|| {
            legacy.iter().filter_map(|tool| {
                let name = tool["name"].as_str()?;
                if name == "server_fog_of_war_set" {
                    return None;
                }
                let mut tool = tool.clone();
                if fog::applies_to(name) {
                    tool["inputSchema"]["properties"]["fog_of_war"] = json!({
                        "type": "string",
                        "enum": ["on", "off"],
                        "description": "Use the user's fog-of-war choice for this call. Full save data requires off."
                    });
                }
                Some(tool)
            }).collect()
        }),
    }
}

/// The registry in its own order (grouped by prefix), each schema stamped with its title, hints
/// and output schema.
fn build_descriptions() -> Vec<Value> {
    let mut tools = schema::list();
    let rank = |tool: &Value| {
        TOOLS
            .iter()
            .position(|entry| tool["name"] == entry.name)
            .unwrap_or(usize::MAX)
    };
    tools.sort_by_key(rank);
    for tool in &mut tools {
        let Some(name) = tool["name"].as_str().map(str::to_string) else {
            continue;
        };
        let meta = find(&name);
        tool["title"] = json!(meta.map_or("Tool", |meta| meta.title));
        let reads = meta.is_some_and(|meta| meta.read_only);
        let destructive = meta.is_some_and(|meta| meta.destructive);
        tool["annotations"] = json!({
            "readOnlyHint": reads,
            "destructiveHint": destructive,
            "idempotentHint": reads,
            "openWorldHint": false,
        });
        tool["outputSchema"] = reply::output_schema(schema::output(&name));
        if let Some(meta) = meta {
            crate::write_guard::stamp_schema(meta, &mut tool["inputSchema"]);
            tool["_meta"] = json!({"backend": meta.backend});
        }
    }
    tools
}

/// Run one tool call and return the structured [`ToolResult`], or `None` when no such tool exists.
pub fn execute(name: &str, arguments: &Value) -> Option<ToolResult> {
    execute_for(WireProtocol::Legacy, name, arguments)
}

fn execute_for(protocol: WireProtocol, name: &str, arguments: &Value) -> Option<ToolResult> {
    let tool = find(name)?;
    let description = describe_for(protocol)
        .iter()
        .find(|entry| entry["name"] == name)?;
    let result = validate::check(name, &description["inputSchema"], arguments)
        .and_then(|()| crate::game::visible_actions::validate_mode(name, arguments))
        .and_then(|()| match protocol {
            WireProtocol::Legacy => fog::enforce(name, arguments),
            WireProtocol::Modern => fog::enforce_request(name, arguments),
        })
        .and_then(|()| {
            if let Some(list) = crate::game::visible_actions::listing(name, arguments) {
                list()
            } else {
                match crate::write_guard::enforce_and_prepare(tool, arguments)? {
                    crate::write_guard::GuardDecision::DryRun(preview) => Ok(preview),
                    crate::write_guard::GuardDecision::Run(_)
                        if protocol == WireProtocol::Modern && name == "server_status" =>
                    {
                        status::status(FogOfWar::Unset)
                    }
                    crate::write_guard::GuardDecision::Run(prepared) => (tool.run)(&prepared),
                }
            }
        });
    Some(result)
}

/// Run one tool call and return the MCP result object, or `None` when no such tool exists (a
/// protocol fault the caller answers as JSON-RPC `-32602`).
pub fn call(name: &str, arguments: &Value) -> Option<Value> {
    call_for(WireProtocol::Legacy, name, arguments)
}

pub(crate) fn call_for(protocol: WireProtocol, name: &str, arguments: &Value) -> Option<Value> {
    execute_for(protocol, name, arguments).map(reply::render)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_advertised_tool_has_a_registry_entry_and_a_schema() {
        let schemas = schema::list();
        let names: Vec<&str> = schemas
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        for name in &names {
            assert!(find(name).is_some(), "{name} has no registry entry");
        }
        for tool in TOOLS {
            assert!(
                names.contains(&tool.name),
                "{} has no schema in the registry",
                tool.name
            );
        }
        assert_eq!(
            names.len(),
            TOOLS.len(),
            "the registry and the schemas disagree"
        );
    }

    #[test]
    fn every_name_carries_its_backend_prefix() {
        for tool in TOOLS {
            let prefix = match tool.backend {
                Backend::SaveReader => "save_",
                Backend::GameBridge => "game_",
                Backend::DesktopFallback => "desktop_",
                Backend::None => "server_",
            };
            assert!(
                tool.name.starts_with(prefix),
                "{} is not {prefix}*",
                tool.name
            );
        }
    }

    /// PR #169 finding 3: after Advanced Setup there is no game setup screen, so the club tool
    /// replies `game_setup: null`; its advertised schema must admit that and the quick start's
    /// string.
    #[test]
    fn new_career_club_output_schema_admits_both_team_choice_screens() {
        let tool = describe()
            .into_iter()
            .find(|t| t["name"] == "game_new_career_club")
            .unwrap();
        let props = &tool["outputSchema"]["properties"];
        let admits = |field: &str, value: &Value| {
            let types: Vec<&str> = match &props[field]["type"] {
                Value::String(t) => vec![t.as_str()],
                Value::Array(ts) => ts.iter().filter_map(Value::as_str).collect(),
                other => panic!("{field} has type {other}"),
            };
            let kind = match value {
                Value::Null => "null",
                Value::String(_) => "string",
                Value::Object(_) => "object",
                Value::Number(_) => "integer",
                other => panic!("unexpected {other}"),
            };
            types.contains(&kind)
        };
        let advanced = json!({
            "nation": { "continent": null, "nation": "Inglaterra" },
            "gender": "Homens",
            "league": "Premier League",
            "club": "Arsenal",
            "game_setup": null,
            "profile": "Aurelio",
            "seed": 7,
            "screen": "GameCreationLoadingScreen",
        });
        let quick = json!({ "game_setup": "Arsenal (Premier League)", "gender": null });
        for reply in [&advanced, &quick] {
            for (field, value) in reply.as_object().unwrap() {
                assert!(
                    admits(field, value),
                    "{field}: {value} is outside the schema"
                );
            }
        }
    }

    #[test]
    fn every_tool_advertises_an_output_schema_with_the_error_shape() {
        for tool in describe() {
            let output = &tool["outputSchema"];
            assert_eq!(output["type"], "object", "{}", tool["name"]);
            assert_eq!(
                output["properties"]["error"]["required"],
                json!(["code", "message", "next_step", "backend", "retryable"]),
                "{}",
                tool["name"]
            );
        }
    }

    #[test]
    fn every_non_read_only_tool_advertises_apply_default_false_and_no_confirm_or_submit() {
        for tool in describe() {
            let name = tool["name"].as_str().unwrap();
            let meta = find(name).unwrap();
            let props = tool["inputSchema"]["properties"].as_object().unwrap();
            if meta.read_only {
                assert!(
                    !props.contains_key("apply"),
                    "read-only tool {name} should not advertise apply"
                );
            } else {
                let apply = props
                    .get("apply")
                    .unwrap_or_else(|| panic!("{name} is missing apply in inputSchema"));
                assert_eq!(apply["type"], json!("boolean"), "{name}");
                assert_eq!(apply["default"], json!(false), "{name}");
                assert!(
                    !props.contains_key("confirm"),
                    "{name} still advertises legacy confirm"
                );
                assert!(
                    !props.contains_key("submit"),
                    "{name} still advertises legacy submit"
                );
                if crate::write_guard::BATCH_COUNT_TOOLS.contains(&name) {
                    assert_eq!(props["expect"]["type"], json!("integer"), "{name}");
                    assert_eq!(props["expect"]["minimum"], json!(0), "{name}");
                }
            }
        }
        let open_action = describe()
            .into_iter()
            .find(|t| t["name"] == "game_inbox_open_action")
            .unwrap();
        let dialog_accept = &open_action["inputSchema"]["properties"]["dialog_accept"];
        assert_eq!(dialog_accept["type"], json!("boolean"));
        assert_eq!(dialog_accept["default"], json!(true));
    }
}

/// Test support: assert that a tool's successful `reply` fits its advertised `outputSchema`,
/// and that every top-level field it carries is declared there (the schema stays open to the
/// plugin's extra fields, so this is what keeps a new field from going undocumented).
#[cfg(test)]
pub(crate) fn assert_reply_declared(tool: &str, reply: &Value) {
    let declared = schema::output(tool);
    let schema = crate::reply::output_schema(declared.clone());
    crate::validate::check(tool, &schema, reply)
        .unwrap_or_else(|error| panic!("{tool} reply does not fit its outputSchema: {error:?}"));
    for key in reply.as_object().expect("a reply object").keys() {
        assert!(
            declared.get(key).is_some(),
            "{tool} replies with {key:?}, which its outputSchema does not declare"
        );
    }
}

/// Test support: check `arguments` against a tool's advertised `inputSchema`.
#[cfg(test)]
pub(crate) fn check_arguments(
    tool: &str,
    arguments: &Value,
) -> Result<(), crate::reply::ToolError> {
    let listed = describe()
        .into_iter()
        .find(|listed| listed["name"] == tool)
        .unwrap_or_else(|| panic!("no tool {tool}"));
    crate::validate::check(tool, &listed["inputSchema"], arguments)
}

/// Test support: a tool's declared output fields.
#[cfg(test)]
pub(crate) fn schema_output_for_test(tool: &str) -> Value {
    schema::output(tool)
}
