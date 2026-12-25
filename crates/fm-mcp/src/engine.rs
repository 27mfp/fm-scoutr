//! Direct in-process engine API over all Football Manager live-game and save-management actions.
//!
//! The desktop app (`fm-app`) and the command line's `fm tool` (`fm-cli`) use this module
//! directly in Rust — no stdio, no JSON-RPC and no external MCP client required — while sharing the exact same schema validation, fog-of-war
//! policy, unified dry-run/live-match write guard and bridge flows as `fm-mcp`.

use serde_json::{Map, Value};

use crate::game::bridge;
use crate::reply::{Backend, Code, ToolError, ToolResult};
use crate::setup::{Check, Live, Machine, doctor};
use crate::tools::{self, Tool};
use crate::write_guard;

/// Functional area of a career/save action, used to group controls in the desktop app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionDomain {
    Career,
    Inbox,
    Tactics,
    MatchDay,
    Squad,
    Recruitment,
    Club,
    Staff,
    Training,
    SaveTools,
    Diagnostics,
}

impl ActionDomain {
    /// Every domain in the order the desktop management workspace displays them.
    pub const ALL: [Self; 11] = [
        Self::Career,
        Self::Inbox,
        Self::Tactics,
        Self::MatchDay,
        Self::Squad,
        Self::Recruitment,
        Self::Club,
        Self::Staff,
        Self::Training,
        Self::SaveTools,
        Self::Diagnostics,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Career => "Career",
            Self::Inbox => "Inbox",
            Self::Tactics => "Tactics",
            Self::MatchDay => "Match Day",
            Self::Squad => "Squad",
            Self::Recruitment => "Recruitment",
            Self::Club => "Club & Board",
            Self::Staff => "Staff",
            Self::Training => "Training",
            Self::SaveTools => "Save Tools",
            Self::Diagnostics => "Diagnostics",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Career => "career",
            Self::Inbox => "inbox",
            Self::Tactics => "tactics",
            Self::MatchDay => "match-day",
            Self::Squad => "squad",
            Self::Recruitment => "recruitment",
            Self::Club => "club",
            Self::Staff => "staff",
            Self::Training => "training",
            Self::SaveTools => "save-tools",
            Self::Diagnostics => "diagnostics",
        }
    }
}

/// Typed representation of a single parameter derived from a tool's JSON Schema.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamKind {
    String,
    Integer {
        minimum: Option<i64>,
        maximum: Option<i64>,
    },
    Number,
    Boolean,
    Enum(Vec<String>),
    /// Arrays, nested objects, or multi-type values edited as JSON.
    Json,
}

/// One parameter of an action, used by the desktop app to build typed forms dynamically.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamSpec {
    pub name: String,
    pub kind: ParamKind,
    pub required: bool,
    pub description: String,
    pub default: Option<Value>,
}

/// Complete metadata for one action in the engine catalog.
#[derive(Clone, Debug)]
pub struct ActionSpec {
    pub name: &'static str,
    pub title: &'static str,
    pub description: String,
    pub domain: ActionDomain,
    pub backend: Backend,
    pub read_only: bool,
    pub destructive: bool,
    pub has_expect_guard: bool,
    pub params: Vec<ParamSpec>,
    pub input_schema: Value,
}

/// Structured live-game state returned by [`probe_live`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveSnapshot {
    pub connected: bool,
    pub addr: String,
    pub phase: Option<String>,
    pub flow_state: Option<String>,
    pub is_live_match: Option<bool>,
    pub match_screen: Option<String>,
    pub open_panels: Vec<String>,
    pub error: Option<String>,
}

impl LiveSnapshot {
    pub fn disconnected(addr: String, error: String) -> Self {
        Self {
            connected: false,
            addr,
            phase: None,
            flow_state: None,
            is_live_match: None,
            match_screen: None,
            open_panels: Vec::new(),
            error: Some(error),
        }
    }

    /// Parse the JSON result of `game_state` into a [`LiveSnapshot`].
    pub fn from_game_state(addr: String, value: &Value) -> Self {
        let phase = value
            .get("phase")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let flow_state = value
            .get("flow_state")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let is_live_match = value.get("is_live_match").and_then(Value::as_bool);
        let match_screen = value
            .get("match_screen")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let open_panels = value
            .get("open_panels")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            connected: true,
            addr,
            phase,
            flow_state,
            is_live_match,
            match_screen,
            open_panels,
            error: None,
        }
    }
}

/// Classify a tool name into its primary management domain.
pub fn domain_for(name: &str) -> ActionDomain {
    match name {
        // Career & lifecycle
        "game_launch"
        | "game_state"
        | "game_preferences_read"
        | "game_preferences_set"
        | "game_load_career"
        | "game_load_save"
        | "game_save"
        | "game_save_as"
        | "game_manager_profile_create"
        | "game_new_career"
        | "game_new_career_advanced"
        | "game_new_career_club"
        | "game_new_career_begin"
        | "game_continue"
        | "game_advance"
        | "game_holiday_go"
        | "game_job_market_read"
        | "game_playable_leagues_manage"
        | "game_cup_draw"
        | "game_job_apply"
        | "game_job_interview"
        | "game_career_manage"
        | "game_friendly_arrange"
        | "game_friendly_cancel"
        | "game_open_panel" => ActionDomain::Career,

        // Inbox, advice, meetings & press
        "game_inbox_list"
        | "game_inbox_mark"
        | "game_inbox_read"
        | "game_inbox_view"
        | "game_inbox_options"
        | "game_inbox_respond"
        | "game_inbox_open_action"
        | "game_advice_apply"
        | "game_meeting"
        | "game_press_conference" => ActionDomain::Inbox,

        // Tactics, roles, instructions, set pieces, Data Hub & opposition report
        "game_tactic_create"
        | "game_tactic_slot_manage"
        | "game_team_selection_preset"
        | "game_tactic_choose"
        | "game_tactics_set"
        | "game_roles_read"
        | "game_role_set"
        | "game_tactic_effectiveness_read"
        | "game_tactics_advice_read"
        | "game_tactics_advice_apply"
        | "game_team_instructions_read"
        | "game_team_instructions_set"
        | "game_player_instructions_read"
        | "game_player_instructions_set"
        | "game_opposition_instructions_read"
        | "game_opposition_instructions_set"
        | "game_set_pieces_setup"
        | "game_set_pieces_manage"
        | "game_set_piece_routine"
        | "game_set_piece_takers_manage"
        | "game_set_piece_priorities"
        | "game_penalties_manage"
        | "game_data_hub_read"
        | "game_opponent_report_read"
        | "game_opposition_report_read"
        | "save_tactics_read" => ActionDomain::Tactics,

        // Match day & selection
        "game_team_sheet"
        | "game_lineup_read"
        | "game_lineup_set"
        | "game_lineup_clear"
        | "game_quick_pick"
        | "game_people"
        | "game_match_play"
        | "game_team_talk"
        | "game_match_sub"
        | "game_match_tactics"
        | "game_match_shout"
        | "game_match_stats_read"
        | "game_match_report_read"
        | "game_match_rules_read"
        | "save_next_match"
        | "save_match_depth_read" => ActionDomain::MatchDay,

        // Squad management
        "game_squad_register"
        | "game_squad_numbers_set"
        | "game_squad_dynamics_read"
        | "game_feedback_read"
        | "game_squad_planner_read"
        | "game_squad_planner_edit"
        | "game_national_pool_read"
        | "game_national_squad_manage"
        | "game_squad_move_player"
        | "game_captains_manage"
        | "game_medical_read"
        | "game_medical_manage"
        | "game_loans_read"
        | "game_promises_read"
        | "game_internationals_read"
        | "game_internationals_manage"
        | "game_discipline_read"
        | "game_discipline_manage"
        | "game_youth_candidates_read"
        | "game_reserve_teams_list"
        | "game_reserve_team_read"
        | "game_player_talk"
        | "game_player_follow"
        | "game_agent_interact"
        | "game_player_action"
        | "game_player_release"
        | "save_squad_list"
        | "save_squad_analyze"
        | "save_squad_planner_read"
        | "save_youth_and_loans_list" => ActionDomain::Squad,

        // Recruitment, scouting, transfers & contracts
        "game_recruitment_read"
        | "game_work_permit_read"
        | "game_newgen_flags"
        | "game_trial_read"
        | "game_expiring_contracts_read"
        | "game_shortlists_list"
        | "game_shortlist_select"
        | "game_shortlists_manage"
        | "game_player_search"
        | "game_player_search_filter"
        | "game_transferroom_read"
        | "game_trial_manage"
        | "game_dof_target_manage"
        | "game_intermediary_manage"
        | "game_transferroom_manage"
        | "game_scout_reports_read"
        | "game_agent_offers_read"
        | "game_agent_offers_manage"
        | "game_player_read"
        | "game_scouting_read"
        | "game_scouting_focus_manage"
        | "game_scouting_manage"
        | "game_shortlist_read"
        | "game_shortlist_manage"
        | "game_transfer_offer"
        | "game_transfer_offer_withdraw"
        | "game_transfer_status"
        | "game_trade_offer"
        | "game_contract_negotiate"
        | "game_player_offer_to_clubs"
        | "game_loan_recall"
        | "game_clause_activate"
        | "game_transfer_activity_read"
        | "game_transfer_clauses_read"
        | "game_transfer_history_read"
        | "save_transfers_search"
        | "save_competition_rankings" => ActionDomain::Recruitment,

        // Club, finances, board, facilities, standings & supporters
        "game_club_values"
        | "game_board_requests"
        | "game_board_request_make"
        | "game_budget_adjust"
        | "game_club_vision_read"
        | "game_club_vision_negotiate"
        | "game_season_expectations_set"
        | "game_squad_bonuses_set"
        | "game_finances_projection_read"
        | "game_affiliates_manage"
        | "game_finances_read"
        | "game_club_facilities_read"
        | "game_standings_read"
        | "game_competitions_list"
        | "game_competition_read"
        | "game_supporters_read"
        | "save_finances_read"
        | "save_facilities_read" => ActionDomain::Club,

        // Staff
        "game_staff_read"
        | "game_staff_search"
        | "game_staff_responsibilities_read"
        | "game_staff_responsibilities_set"
        | "game_staff_responsibility_assign"
        | "game_staff_adverts_manage"
        | "game_staff_advert_place"
        | "game_staff_advert_applicants"
        | "game_staff_hire"
        | "game_staff_dismiss"
        | "save_staff_list"
        | "save_staff_search" => ActionDomain::Staff,

        // Training & mentoring
        "game_training_intensity_read"
        | "game_training_intensity_set"
        | "game_training_schedule_set"
        | "game_training_schedule_manage"
        | "game_training_coaches_manage"
        | "game_player_training_manage"
        | "game_individual_training_read"
        | "game_individual_training_set"
        | "game_mentoring_manage"
        | "game_mentoring_group_set"
        | "save_training_read" => ActionDomain::Training,

        // Offline save tools
        other if other.starts_with("save_") => ActionDomain::SaveTools,

        // Diagnostics, low-level UI, desktop fallback & server controls
        _ => ActionDomain::Diagnostics,
    }
}

/// Parse parameter specs from a stamped JSON Schema object.
///
/// The `apply` flag is omitted from regular form parameters because the desktop UI provides
/// dedicated Preview (Dry Run) and Apply buttons for every mutating action.
fn parse_params(schema: &Value) -> Vec<ParamSpec> {
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Vec::new();
    };

    let mut params = Vec::new();
    for (name, prop) in properties {
        if name == "apply" {
            continue;
        }
        let kind = parse_param_kind(prop);
        let description = prop
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let default = prop.get("default").cloned();
        params.push(ParamSpec {
            name: name.clone(),
            kind,
            required: required.contains(&name.as_str()),
            description,
            default,
        });
    }
    // Required fields first, keeping schema order within each group.
    params.sort_by_key(|param| (!param.required, param.name == "expect"));
    params
}

fn parse_param_kind(prop: &Value) -> ParamKind {
    if let Some(values) = prop.get("enum").and_then(Value::as_array) {
        let strings: Vec<String> = values
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        if !strings.is_empty() && strings.len() == values.len() {
            return ParamKind::Enum(strings);
        }
    }
    match prop.get("type").and_then(Value::as_str) {
        Some("string") => ParamKind::String,
        Some("integer") => ParamKind::Integer {
            minimum: prop.get("minimum").and_then(Value::as_i64),
            maximum: prop.get("maximum").and_then(Value::as_i64),
        },
        Some("number") => ParamKind::Number,
        Some("boolean") => ParamKind::Boolean,
        _ => ParamKind::Json,
    }
}

fn build_spec(tool: &'static Tool, described: &Value) -> ActionSpec {
    let input_schema = described
        .get("inputSchema")
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let description = described
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let params = parse_params(&input_schema);
    ActionSpec {
        name: tool.name,
        title: tool.title,
        description,
        domain: domain_for(tool.name),
        backend: tool.backend,
        read_only: tool.read_only,
        destructive: tool.destructive,
        has_expect_guard: write_guard::BATCH_COUNT_TOOLS.contains(&tool.name),
        params,
        input_schema,
    }
}

/// Every action the engine provides, with parsed parameter metadata and domain grouping.
pub fn catalog() -> Vec<ActionSpec> {
    let described = tools::describe();
    let mut specs = Vec::with_capacity(tools::TOOLS.len());
    for tool in tools::TOOLS {
        if let Some(entry) = described.iter().find(|entry| entry["name"] == tool.name) {
            specs.push(build_spec(tool, entry));
        }
    }
    specs
}

/// Metadata for one named action, if it exists.
pub fn action(name: &str) -> Option<ActionSpec> {
    let tool = tools::find(name)?;
    let entry = tools::describe()
        .into_iter()
        .find(|entry| entry["name"] == tool.name)?;
    Some(build_spec(tool, &entry))
}

/// Whether these arguments select a write, including tools with both read and write modes.
pub fn requires_apply(name: &str, arguments: &Value) -> bool {
    tools::find(name).is_some_and(|tool| !tool.read_only)
        && crate::game::visible_actions::listing(name, arguments).is_none()
        && !write_guard::is_read_only_call(name, arguments)
}

/// Execute any engine action directly in-process, applying schema validation, fog-of-war policy
/// and the unified write guard.
pub fn execute(name: &str, arguments: &Value) -> ToolResult {
    tools::execute(name, arguments).unwrap_or_else(|| {
        Err(ToolError::new(
            Code::NotFound,
            Backend::None,
            format!("unknown action {name:?}"),
            "Choose a known action from the Manage catalog.",
        ))
    })
}

/// Probe the live game bridge once (`game_state`) without mutating anything.
pub fn probe_live() -> LiveSnapshot {
    let addr = bridge::addr();
    match bridge::game_state() {
        Ok(state) => LiveSnapshot::from_game_state(addr, &state),
        Err(err) => LiveSnapshot::disconnected(addr, err.message),
    }
}

/// Run the bridge/plugin installation doctor checks for the desktop Settings screen.
pub fn run_doctor(saves_count: usize, newest_save: Option<String>) -> Vec<Check> {
    let machine = Machine::from_env(None);
    let bridge_check = match bridge::ping() {
        Ok(reply) => Ok(format!("{} ({reply})", bridge::addr())),
        Err(err) => Err(err.to_string()),
    };
    let live = Live {
        bridge: bridge_check,
        saves: saves_count,
        newest_save,
    };
    doctor(&machine, &live, "fm-scoutr")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, TestServer, id_of};

    #[test]
    fn catalog_covers_every_registered_tool_with_parsed_params() {
        let specs = catalog();
        assert_eq!(specs.len(), tools::TOOLS.len());
        // Every non-read-only tool omits `apply` from form params because the UI owns Preview/Apply.
        for spec in &specs {
            assert!(
                !spec.params.iter().any(|p| p.name == "apply"),
                "{} leaked apply into form params",
                spec.name
            );
        }
        let tactics = action("game_tactics_set").expect("game_tactics_set exists");
        assert_eq!(tactics.domain, ActionDomain::Tactics);
        assert!(!tactics.read_only);
        assert!(tactics.params.iter().any(|p| p.name == "mentality"));
    }

    #[test]
    fn execute_unknown_action_returns_not_found() {
        let err = execute("does_not_exist", &json!({})).unwrap_err();
        assert_eq!(err.code, Code::NotFound);
    }

    #[test]
    fn execute_respects_dry_run_guard_by_default() {
        let result = execute(
            "game_tactics_set",
            &json!({"formation": "4-3-3", "mentality": "attacking"}),
        )
        .expect("dry run succeeds without a running game");
        assert_eq!(result["dry_run"], json!(true));
        assert_eq!(result["applied"], json!(false));
        assert_eq!(result["tool"], json!("game_tactics_set"));
    }

    #[test]
    fn probe_live_reads_state_from_bridge_and_parses_fields() {
        let server = TestServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"phase":"in_game","flow_state":"CanContinue","is_live_match":false,"open_panels":["PortalScreen"]}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        let snap = probe_live();
        assert!(snap.connected);
        assert_eq!(snap.phase.as_deref(), Some("in_game"));
        assert_eq!(snap.flow_state.as_deref(), Some("CanContinue"));
        assert_eq!(snap.is_live_match, Some(false));
        assert_eq!(snap.open_panels, vec![String::from("PortalScreen")]);
    }

    #[test]
    fn addr_override_takes_precedence_and_clears_cleanly() {
        let server = TestServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"phase":"main_menu","is_live_match":null}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set("127.0.0.1:1");
        bridge::set_addr_override(Some(server.addr().to_owned()));
        assert_eq!(bridge::addr(), server.addr());
        let snap = probe_live();
        bridge::set_addr_override(None);
        assert!(snap.connected);
        assert_eq!(snap.phase.as_deref(), Some("main_menu"));
        assert_eq!(bridge::addr(), "127.0.0.1:1");
    }
}
