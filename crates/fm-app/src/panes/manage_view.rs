//! Window-free state, form validation and result formatting for the Manage workspace.
//!
//! Every live-game and save-management action in `fm_mcp::engine` is driven through this model:
//! - Curated domain tabs (Career, Inbox, Tactics, Match Day, Squad, Recruitment, Club & Board,
//!   Staff, Training, Save Tools, Diagnostics) plus a searchable All Actions workbench.
//! - Schema-driven typed forms with two-step Preview (Dry Run) -> Apply safety, carrying
//!   `planned_count` into `expect` automatically for batch writes.
//! - Structured result rendering (KPI chips, tables, nested key/value groups) and interactive
//!   inbox message / option / advice extraction.
//! - Persistent edit-journal discovery for the Saves tab's Undo History.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use fm_mcp::engine::{self, ActionDomain, ActionSpec, LiveSnapshot, ParamKind};
use fm_mcp::reply::{Backend, ToolError};
use fm_mcp::setup::Check;
use serde_json::{Map, Value, json};

/// Maximum number of action runs retained in the session log.
pub const MAX_HISTORY: usize = 50;

/// Sub-tabs inside the Manage workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ManageTab {
    #[default]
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
    AllActions,
}

impl ManageTab {
    pub const ALL: [Self; 12] = [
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
        Self::AllActions,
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
            Self::AllActions => "All Actions",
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
            Self::AllActions => "all-actions",
        }
    }

    pub fn domain(self) -> Option<ActionDomain> {
        match self {
            Self::Career => Some(ActionDomain::Career),
            Self::Inbox => Some(ActionDomain::Inbox),
            Self::Tactics => Some(ActionDomain::Tactics),
            Self::MatchDay => Some(ActionDomain::MatchDay),
            Self::Squad => Some(ActionDomain::Squad),
            Self::Recruitment => Some(ActionDomain::Recruitment),
            Self::Club => Some(ActionDomain::Club),
            Self::Staff => Some(ActionDomain::Staff),
            Self::Training => Some(ActionDomain::Training),
            Self::SaveTools => Some(ActionDomain::SaveTools),
            Self::Diagnostics => Some(ActionDomain::Diagnostics),
            Self::AllActions => None,
        }
    }

    pub fn from_domain(domain: ActionDomain) -> Self {
        match domain {
            ActionDomain::Career => Self::Career,
            ActionDomain::Inbox => Self::Inbox,
            ActionDomain::Tactics => Self::Tactics,
            ActionDomain::MatchDay => Self::MatchDay,
            ActionDomain::Squad => Self::Squad,
            ActionDomain::Recruitment => Self::Recruitment,
            ActionDomain::Club => Self::Club,
            ActionDomain::Staff => Self::Staff,
            ActionDomain::Training => Self::Training,
            ActionDomain::SaveTools => Self::SaveTools,
            ActionDomain::Diagnostics => Self::Diagnostics,
        }
    }
}

/// Curated one-click read or workflow shortcut shown at the top of a domain tab.
#[derive(Clone, Debug)]
pub struct QuickShortcut {
    pub label: &'static str,
    pub action: &'static str,
    /// If true, clicking runs immediately (read-only or dry-run preview); if false, opens the form.
    pub run_immediately: bool,
    pub default_args: Value,
}

impl QuickShortcut {
    pub fn read(label: &'static str, action: &'static str) -> Self {
        Self {
            label,
            action,
            run_immediately: true,
            default_args: json!({}),
        }
    }

    pub fn read_with(label: &'static str, action: &'static str, args: Value) -> Self {
        Self {
            label,
            action,
            run_immediately: true,
            default_args: args,
        }
    }

    pub fn open(label: &'static str, action: &'static str) -> Self {
        Self {
            label,
            action,
            run_immediately: false,
            default_args: json!({}),
        }
    }
}

/// Curated quick shortcuts for each management tab.
pub fn shortcuts_for(tab: ManageTab) -> Vec<QuickShortcut> {
    match tab {
        ManageTab::Career => vec![
            QuickShortcut::read("Check Game State", "game_state"),
            QuickShortcut::read("Next Match", "save_next_match"),
            QuickShortcut::read("Job Market", "game_job_market_read"),
            QuickShortcut::read("My Contract", "game_career_manage"),
            QuickShortcut::open("Advance Time", "game_advance"),
            QuickShortcut::open("Go on Holiday", "game_holiday_go"),
            QuickShortcut::open("Arrange Friendly", "game_friendly_arrange"),
            QuickShortcut::open("Save As…", "game_save_as"),
            QuickShortcut::open("Load Save…", "game_load_save"),
            QuickShortcut::open("New Career", "game_new_career"),
        ],
        ManageTab::Inbox => vec![
            QuickShortcut::read("Refresh Inbox", "game_inbox_list"),
            QuickShortcut::read_with(
                "Inbox + Details",
                "game_inbox_list",
                json!({"detail": true, "sender": true}),
            ),
            QuickShortcut::open("View Message & Advice", "game_inbox_view"),
            QuickShortcut::open("Reply to Message", "game_inbox_respond"),
            QuickShortcut::open("Apply Staff Advice", "game_advice_apply"),
            QuickShortcut::open("Team Meeting", "game_meeting"),
            QuickShortcut::open("Press Conference", "game_press_conference"),
        ],
        ManageTab::Tactics => vec![
            QuickShortcut::read("Tactic Effectiveness", "game_tactic_effectiveness_read"),
            QuickShortcut::read("Tactical Roles", "game_roles_read"),
            QuickShortcut::read("Team Instructions", "game_team_instructions_read"),
            QuickShortcut::read(
                "Opposition Instructions",
                "game_opposition_instructions_read",
            ),
            QuickShortcut::read("Data Hub", "game_data_hub_read"),
            QuickShortcut::read("Opposition Report", "game_opposition_report_read"),
            QuickShortcut::read("Stored Tactics (Save)", "save_tactics_read"),
            QuickShortcut::open("Set Formation/Mentality", "game_tactics_set"),
            QuickShortcut::open("Set Role", "game_role_set"),
            QuickShortcut::open("Set Pieces Routine", "game_set_piece_routine"),
            QuickShortcut::open("Set Piece Priorities", "game_set_piece_priorities"),
            QuickShortcut::open("Penalty Takers", "game_penalties_manage"),
        ],
        ManageTab::MatchDay => vec![
            QuickShortcut::read("Team Sheet", "game_team_sheet"),
            QuickShortcut::read("Read Lineup", "game_lineup_read"),
            QuickShortcut::read("Live Match Stats", "game_match_stats_read"),
            QuickShortcut::read("Match Report", "game_match_report_read"),
            QuickShortcut::read("Match Depth (Save)", "save_match_depth_read"),
            QuickShortcut::open("Quick Pick XI", "game_quick_pick"),
            QuickShortcut::open("Set Lineup Slot", "game_lineup_set"),
            QuickShortcut::open("Play Match", "game_match_play"),
            QuickShortcut::open("Team Talk", "game_team_talk"),
            QuickShortcut::open("Live Substitution", "game_match_sub"),
            QuickShortcut::open("Live Tactics", "game_match_tactics"),
            QuickShortcut::open("Touchline Shout", "game_match_shout"),
        ],
        ManageTab::Squad => vec![
            QuickShortcut::read("Squad Dynamics", "game_squad_dynamics_read"),
            QuickShortcut::read("Medical Centre", "game_medical_read"),
            QuickShortcut::read("Promises", "game_promises_read"),
            QuickShortcut::read("Captains", "game_captains_manage"),
            QuickShortcut::read("Squad Planner", "game_squad_planner_read"),
            QuickShortcut::read("Internationals", "game_internationals_read"),
            QuickShortcut::read("Discipline", "game_discipline_read"),
            QuickShortcut::read("Youth Intake", "game_youth_candidates_read"),
            QuickShortcut::open("Register Squad", "game_squad_register"),
            QuickShortcut::open("Squad Numbers", "game_squad_numbers_set"),
            QuickShortcut::open("Talk to Player", "game_player_talk"),
            QuickShortcut::open("Move Squad / Affiliate", "game_squad_move_player"),
            QuickShortcut::open("Player Actions Menu", "game_player_action"),
        ],
        ManageTab::Recruitment => vec![
            QuickShortcut::read("Scout Reports", "game_recruitment_read"),
            QuickShortcut::read("Scouting & Focuses", "game_scouting_read"),
            QuickShortcut::read("Live Shortlist", "game_shortlist_read"),
            QuickShortcut::read("Transfer Activity", "game_transfer_activity_read"),
            QuickShortcut::read("Transfer Clauses", "game_transfer_clauses_read"),
            QuickShortcut::read("Transfer History", "game_transfer_history_read"),
            QuickShortcut::read("League Stat Rankings", "save_competition_rankings"),
            QuickShortcut::open("Player Live Report", "game_player_read"),
            QuickShortcut::open("Make Transfer / Loan Offer", "game_transfer_offer"),
            QuickShortcut::open("Negotiate Contract", "game_contract_negotiate"),
            QuickShortcut::open("Answer Incoming Offer", "game_trade_offer"),
            QuickShortcut::open("Offer via TransferRoom", "game_player_offer_to_clubs"),
            QuickShortcut::open("Transfer Status", "game_transfer_status"),
        ],
        ManageTab::Club => vec![
            QuickShortcut::read("Club Vision", "game_club_vision_read"),
            QuickShortcut::read("Board Requests", "game_board_requests"),
            QuickShortcut::read("Facilities & Affiliates", "game_club_facilities_read"),
            QuickShortcut::read("League Standings", "game_standings_read"),
            QuickShortcut::read("Supporters", "game_supporters_read"),
            QuickShortcut::read("Monthly Finances (Save)", "save_finances_read"),
            QuickShortcut::open("Adjust Budget", "game_budget_adjust"),
            QuickShortcut::open("Make Board Request", "game_board_request_make"),
            QuickShortcut::open("Read Club Values", "game_club_values"),
        ],
        ManageTab::Staff => vec![
            QuickShortcut::read("Club Staff (Save)", "save_staff_list"),
            QuickShortcut::read("Responsibilities", "game_staff_responsibilities_read"),
            QuickShortcut::open("Toggle Responsibility", "game_staff_responsibilities_set"),
            QuickShortcut::open("Assign Responsibility", "game_staff_responsibility_assign"),
            QuickShortcut::open("Place Job Advert", "game_staff_advert_place"),
            QuickShortcut::open("Hire Staff", "game_staff_hire"),
            QuickShortcut::open("Dismiss Staff", "game_staff_dismiss"),
            QuickShortcut::open("Search Staff (Save)", "save_staff_search"),
        ],
        ManageTab::Training => vec![
            QuickShortcut::read("Training Overview (Save)", "save_training_read"),
            QuickShortcut::read("Training Intensity", "game_training_intensity_read"),
            QuickShortcut::read("Individual Training", "game_individual_training_read"),
            QuickShortcut::read("Mentoring Groups", "game_mentoring_manage"),
            QuickShortcut::open("Set Training Intensity", "game_training_intensity_set"),
            QuickShortcut::open("Edit Weekly Schedule", "game_training_schedule_set"),
            QuickShortcut::open("Set Individual Training", "game_individual_training_set"),
            QuickShortcut::open("Set Mentoring Members", "game_mentoring_group_set"),
        ],
        ManageTab::SaveTools => vec![
            QuickShortcut::read("List Saves", "save_list"),
            QuickShortcut::read("List Native Tables", "save_tables_list"),
            QuickShortcut::read("Writable Fields & Presets", "save_presets_list"),
            QuickShortcut::read("Catalog Snapshots", "save_catalog_list"),
            QuickShortcut::open("Search Transfer Targets", "save_transfers_search"),
            QuickShortcut::open("Analyze Squad (Save)", "save_squad_analyze"),
            QuickShortcut::open("Youth & Loans (Save)", "save_youth_and_loans_list"),
        ],
        ManageTab::Diagnostics => vec![
            QuickShortcut::read("Server Status", "server_status"),
            QuickShortcut::read("Game UI Tree", "game_ui_tree"),
            QuickShortcut::open("Find UI Controls", "game_ui_find"),
            QuickShortcut::open("Event Log", "game_event_log"),
            QuickShortcut::open("Inspect Reference Fields", "game_debug_reference_fields"),
            QuickShortcut::open("Inspect Inbox Fields", "game_debug_inbox_fields"),
        ],
        ManageTab::AllActions => Vec::new(),
    }
}

/// Structured failure captured from an engine call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionFailure {
    pub code: String,
    pub message: String,
    pub next_step: String,
    pub retryable: bool,
}

impl From<ToolError> for ActionFailure {
    fn from(error: ToolError) -> Self {
        Self {
            code: serde_json::to_value(error.code)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| format!("{:?}", error.code)),
            message: error.message,
            next_step: error.next_step,
            retryable: error.retryable,
        }
    }
}

/// One executed action and its result.
#[derive(Clone, Debug)]
pub struct ActionRun {
    pub id: u64,
    pub action_name: String,
    pub action_title: String,
    pub arguments: Value,
    pub applied: bool,
    pub ms: f64,
    pub outcome: Result<Value, ActionFailure>,
    pub planned_count: Option<u64>,
}

impl ActionRun {
    pub fn from_result(
        id: u64,
        action_name: String,
        action_title: String,
        arguments: Value,
        applied: bool,
        ms: f64,
        result: Result<Value, ToolError>,
    ) -> Self {
        let outcome = result.map_err(ActionFailure::from);
        let planned_count = outcome
            .as_ref()
            .ok()
            .and_then(|val| val.get("planned_count").and_then(Value::as_u64));
        Self {
            id,
            action_name,
            action_title,
            arguments,
            applied,
            ms,
            outcome,
            planned_count,
        }
    }

    pub fn is_dry_run(&self) -> bool {
        self.outcome.as_ref().is_ok_and(|val| {
            val.get("dry_run").and_then(Value::as_bool) == Some(true)
                || val.get("applied").and_then(Value::as_bool) == Some(false)
        })
    }

    /// Short single-line summary for history rows and status banners.
    pub fn summary_line(&self) -> String {
        match &self.outcome {
            Ok(val) => {
                if self.is_dry_run() {
                    if let Some(count) = self.planned_count {
                        return format!(
                            "Preview (dry run) · {count} planned item(s) · {:.0} ms",
                            self.ms
                        );
                    }
                    return format!("Preview (dry run) · nothing changed · {:.0} ms", self.ms);
                }
                if let Some(msg) = val
                    .get("summary")
                    .or_else(|| val.get("status"))
                    .or_else(|| val.get("flow_state"))
                    .or_else(|| val.get("phase"))
                    .and_then(Value::as_str)
                {
                    return format!("{msg} · {:.0} ms", self.ms);
                }
                if let Some(count) = val.get("count").and_then(Value::as_u64) {
                    return format!("{count} item(s) · {:.0} ms", self.ms);
                }
                format!(
                    "{} · {:.0} ms",
                    if self.applied { "Applied" } else { "Done" },
                    self.ms
                )
            }
            Err(err) => format!("{}: {}", err.code, err.message),
        }
    }
}

/// Interactive inbox row parsed from `game_inbox_list`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxMessageRow {
    pub index: i64,
    pub title: String,
    pub sender: Option<String>,
    pub date: Option<String>,
    pub unread: bool,
    pub has_options: bool,
    pub is_blocker: bool,
}

/// Interactive inbox response option parsed from `game_inbox_options`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxOptionRow {
    pub index: i64,
    pub label: String,
    pub action_id: Option<i64>,
    pub requires_confirmation: bool,
}

/// Extract inbox rows from a `game_inbox_list` payload.
pub fn parse_inbox_list(value: &Value) -> Vec<InboxMessageRow> {
    let items = value
        .get("messages")
        .and_then(Value::as_array)
        .or_else(|| value.as_array());
    let Some(items) = items else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .map(|(fallback_idx, item)| {
            let index = item
                .get("index")
                .and_then(Value::as_i64)
                .unwrap_or(fallback_idx as i64);
            let title = item
                .get("title")
                .or_else(|| item.get("subject"))
                .or_else(|| item.get("headline"))
                .and_then(Value::as_str)
                .unwrap_or("(Untitled message)")
                .to_owned();
            let sender = item
                .get("sender")
                .and_then(|s| {
                    s.as_str()
                        .map(str::to_owned)
                        .or_else(|| s.get("name").and_then(Value::as_str).map(str::to_owned))
                })
                .or_else(|| {
                    item.get("sender_name")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
            let date = item
                .get("date")
                .or_else(|| item.get("time"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let unread = item
                .get("read")
                .and_then(Value::as_bool)
                .map(|r| !r)
                .or_else(|| item.get("unread").and_then(Value::as_bool))
                .unwrap_or(false);
            let has_options = item
                .get("has_options")
                .or_else(|| item.get("must_respond"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || item
                    .get("options_count")
                    .and_then(Value::as_u64)
                    .is_some_and(|c| c > 0);
            let is_blocker = item
                .get("must_respond")
                .or_else(|| item.get("is_blocker"))
                .or_else(|| item.get("blocking"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            InboxMessageRow {
                index,
                title,
                sender,
                date,
                unread,
                has_options,
                is_blocker,
            }
        })
        .collect()
}

/// Extract response options from a `game_inbox_options` payload.
pub fn parse_inbox_options(value: &Value) -> Vec<InboxOptionRow> {
    let items = value
        .get("options")
        .and_then(Value::as_array)
        .or_else(|| value.as_array());
    let Some(items) = items else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .map(|(fallback_idx, item)| {
            let index = item
                .get("index")
                .or_else(|| item.get("option_index"))
                .and_then(Value::as_i64)
                .unwrap_or(fallback_idx as i64);
            let label = item
                .get("text")
                .or_else(|| item.get("label"))
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("Option")
                .to_owned();
            let action_id = item.get("action_id").and_then(Value::as_i64);
            let requires_confirmation = item
                .get("requires_confirmation")
                .or_else(|| item.get("confirmation"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            InboxOptionRow {
                index,
                label,
                action_id,
                requires_confirmation,
            }
        })
        .collect()
}

/// A structured table extracted from an array of JSON objects inside an action result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultTable {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
}

/// Generic human-readable presentation of any engine JSON reply.
#[derive(Clone, Debug, Default)]
pub struct FormattedResult {
    pub scalars: Vec<(String, String)>,
    pub tables: Vec<ResultTable>,
    pub lists: Vec<(String, Vec<String>)>,
    pub nested: Vec<(String, Vec<(String, String)>)>,
    pub raw_json: String,
}

const MAX_RESULT_TABLE_ROWS: usize = 60;
const MAX_RESULT_TABLE_COLS: usize = 8;

/// Format any JSON value into structured chips, tables and key/value blocks.
pub fn format_result(value: &Value) -> FormattedResult {
    let raw_json = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
    let mut out = FormattedResult {
        raw_json,
        ..Default::default()
    };
    let Some(obj) = value.as_object() else {
        out.scalars
            .push((String::from("Value"), scalar_text(value)));
        return out;
    };
    for (key, val) in obj {
        match val {
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
                out.scalars.push((key.clone(), scalar_text(val)));
            }
            Value::Array(items) => {
                if items.is_empty() {
                    out.scalars.push((key.clone(), String::from("0 items")));
                } else if items.iter().all(Value::is_object) {
                    out.tables.push(build_table(key, items));
                } else {
                    let lines: Vec<String> = items
                        .iter()
                        .take(MAX_RESULT_TABLE_ROWS)
                        .map(scalar_text)
                        .collect();
                    out.lists.push((key.clone(), lines));
                }
            }
            Value::Object(map) => {
                let mut rows = Vec::new();
                for (sub_k, sub_v) in map {
                    rows.push((sub_k.clone(), scalar_text(sub_v)));
                }
                out.nested.push((key.clone(), rows));
            }
        }
    }
    out
}

fn build_table(title: &str, items: &[Value]) -> ResultTable {
    let mut columns: Vec<String> = Vec::new();
    for item in items.iter().take(10) {
        if let Some(map) = item.as_object() {
            for key in map.keys() {
                if !columns.contains(key) && columns.len() < MAX_RESULT_TABLE_COLS {
                    columns.push(key.clone());
                }
            }
        }
    }
    let rows = items
        .iter()
        .take(MAX_RESULT_TABLE_ROWS)
        .map(|item| {
            columns
                .iter()
                .map(|col| item.get(col).map(scalar_text).unwrap_or_else(|| "—".into()))
                .collect()
        })
        .collect();
    ResultTable {
        title: title.to_owned(),
        columns,
        rows,
        total_rows: items.len(),
    }
}

fn scalar_text(val: &Value) -> String {
    match val {
        Value::Null => String::from("—"),
        Value::Bool(b) => if *b { "Yes" } else { "No" }.to_owned(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => {
            if s.len() > 260 {
                format!("{}…", s.chars().take(260).collect::<String>())
            } else {
                s.clone()
            }
        }
        Value::Array(items) => format!("[{} items]", items.len()),
        Value::Object(map) => format!("{{{} fields}}", map.len()),
    }
}

/// Editable parameter form for one selected [`ActionSpec`].
#[derive(Clone, Debug)]
pub struct ActionForm {
    pub spec: ActionSpec,
    /// Text values for String, Integer, Number, Enum and Json params.
    pub text_values: HashMap<String, String>,
    /// Tri-state values for Boolean params (`None` = omit / use default).
    pub bool_values: HashMap<String, Option<bool>>,
    pub validation_error: Option<String>,
}

impl ActionForm {
    pub fn new(spec: ActionSpec) -> Self {
        Self {
            spec,
            text_values: HashMap::new(),
            bool_values: HashMap::new(),
            validation_error: None,
        }
    }

    /// Pre-populate form fields from a JSON object (e.g. from a player drawer or quick shortcut).
    pub fn prefill(&mut self, args: &Value) {
        let Some(map) = args.as_object() else {
            return;
        };
        for param in &self.spec.params {
            let Some(val) = map.get(&param.name) else {
                continue;
            };
            match &param.kind {
                ParamKind::Boolean => {
                    self.bool_values.insert(param.name.clone(), val.as_bool());
                }
                ParamKind::String | ParamKind::Enum(_) => {
                    if let Some(s) = val.as_str() {
                        self.text_values.insert(param.name.clone(), s.to_owned());
                    }
                }
                ParamKind::Integer { .. } | ParamKind::Number => {
                    if let Some(n) = val.as_i64() {
                        self.text_values.insert(param.name.clone(), n.to_string());
                    } else if let Some(n) = val.as_f64() {
                        self.text_values.insert(param.name.clone(), n.to_string());
                    }
                }
                ParamKind::Json => {
                    self.text_values.insert(param.name.clone(), val.to_string());
                }
            }
        }
        self.validation_error = None;
    }

    pub fn set_text(&mut self, name: &str, value: String) {
        if value.is_empty() {
            self.text_values.remove(name);
        } else {
            self.text_values.insert(name.to_owned(), value);
        }
        self.validation_error = None;
    }

    pub fn set_bool(&mut self, name: &str, value: Option<bool>) {
        self.bool_values.insert(name.to_owned(), value);
        self.validation_error = None;
    }

    pub fn clear(&mut self) {
        self.text_values.clear();
        self.bool_values.clear();
        self.validation_error = None;
    }

    /// Build the JSON arguments object for `fm_mcp::engine::execute`.
    ///
    /// When `apply` is true on a mutating action, `"apply": true` is stamped and, if the tool
    /// supports `expect` and the user did not set one manually, `planned_count` from the last dry
    /// run is attached automatically for count-agreement safety.
    pub fn build_arguments(
        &self,
        apply: bool,
        planned_count: Option<u64>,
    ) -> Result<Value, String> {
        let mut map = Map::new();
        for param in &self.spec.params {
            match &param.kind {
                ParamKind::Boolean => {
                    if let Some(Some(b)) = self.bool_values.get(&param.name) {
                        map.insert(param.name.clone(), Value::Bool(*b));
                    } else if param.required {
                        return Err(format!("{} is required.", param.name));
                    }
                }
                ParamKind::String | ParamKind::Enum(_) => {
                    let raw = self
                        .text_values
                        .get(&param.name)
                        .map(String::as_str)
                        .unwrap_or("")
                        .trim();
                    if raw.is_empty() {
                        if param.required {
                            return Err(format!("{} is required.", param.name));
                        }
                        continue;
                    }
                    if let ParamKind::Enum(allowed) = &param.kind
                        && !allowed.iter().any(|opt| opt == raw)
                    {
                        return Err(format!(
                            "{} must be one of: {}.",
                            param.name,
                            allowed.join(", ")
                        ));
                    }
                    map.insert(param.name.clone(), Value::String(raw.to_owned()));
                }
                ParamKind::Integer { minimum, maximum } => {
                    let raw = self
                        .text_values
                        .get(&param.name)
                        .map(String::as_str)
                        .unwrap_or("")
                        .trim();
                    if raw.is_empty() {
                        if param.required {
                            return Err(format!("{} is required.", param.name));
                        }
                        continue;
                    }
                    let parsed: i64 = raw
                        .parse()
                        .map_err(|_| format!("{} must be a whole number.", param.name))?;
                    if let Some(min) = minimum
                        && parsed < *min
                    {
                        return Err(format!("{} must be at least {min}.", param.name));
                    }
                    if let Some(max) = maximum
                        && parsed > *max
                    {
                        return Err(format!("{} must be at most {max}.", param.name));
                    }
                    map.insert(param.name.clone(), json!(parsed));
                }
                ParamKind::Number => {
                    let raw = self
                        .text_values
                        .get(&param.name)
                        .map(String::as_str)
                        .unwrap_or("")
                        .trim();
                    if raw.is_empty() {
                        if param.required {
                            return Err(format!("{} is required.", param.name));
                        }
                        continue;
                    }
                    let parsed: f64 = raw
                        .parse()
                        .map_err(|_| format!("{} must be a number.", param.name))?;
                    if !parsed.is_finite() {
                        return Err(format!("{} must be a finite number.", param.name));
                    }
                    map.insert(param.name.clone(), json!(parsed));
                }
                ParamKind::Json => {
                    let raw = self
                        .text_values
                        .get(&param.name)
                        .map(String::as_str)
                        .unwrap_or("")
                        .trim();
                    if raw.is_empty() {
                        if param.required {
                            return Err(format!("{} is required.", param.name));
                        }
                        continue;
                    }
                    let parsed: Value = serde_json::from_str(raw)
                        .map_err(|error| format!("{} must be valid JSON ({error}).", param.name))?;
                    map.insert(param.name.clone(), parsed);
                }
            }
        }
        if !self.spec.read_only {
            map.insert(String::from("apply"), Value::Bool(apply));
            if apply
                && self.spec.has_expect_guard
                && !map.contains_key("expect")
                && let Some(count) = planned_count
            {
                map.insert(String::from("expect"), json!(count));
            }
        }
        Ok(Value::Object(map))
    }
}

/// Summary of one persisted JSONL edit journal from `<catalog_dir>/edits/`, for Undo History.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalItem {
    pub path: PathBuf,
    pub file_name: String,
    pub timestamp: String,
    pub source_name: String,
    pub output_path: PathBuf,
    pub output_name: String,
    pub output_exists: bool,
    pub edit_count: usize,
    pub sample_fields: Vec<String>,
}

/// Scan `<catalog_dir>/edits/*.jsonl` and read every valid patch journal, newest first.
pub fn list_journals(catalog_path: &Path) -> Vec<JournalItem> {
    let folder = catalog_path
        .parent()
        .map(|parent| parent.join("edits"))
        .unwrap_or_else(|| PathBuf::from("edits"));
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
            continue;
        }
        let Ok(journal) = fm_core::patch::Journal::read(&path) else {
            continue;
        };
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let output_path = PathBuf::from(&journal.header.output);
        let output_name = output_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| journal.header.output.clone());
        let source_name = Path::new(&journal.header.source)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| journal.header.source.clone());
        let mut sample_fields: Vec<String> = Vec::new();
        for edit in &journal.edits {
            if !sample_fields.contains(&edit.field) && sample_fields.len() < 4 {
                sample_fields.push(edit.field.clone());
            }
        }
        items.push(JournalItem {
            path,
            file_name,
            timestamp: journal.header.timestamp,
            source_name,
            output_exists: output_path.is_file(),
            output_path,
            output_name,
            edit_count: journal.edits.len(),
            sample_fields,
        });
    }
    items.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    items
}

/// Full window-free state of the Manage workspace.
pub struct ManageView {
    pub tab: ManageTab,
    pub catalog: Vec<ActionSpec>,
    pub live: Option<LiveSnapshot>,
    pub probing_live: bool,
    pub form: Option<ActionForm>,
    pub running_action: Option<String>,
    pub next_run_id: u64,
    pub last_run: Option<ActionRun>,
    pub history: Vec<ActionRun>,
    /// Cached interactive inbox state when `game_inbox_list` / `game_inbox_options` run.
    pub inbox_messages: Vec<InboxMessageRow>,
    pub selected_inbox: Option<i64>,
    pub inbox_options: Vec<InboxOptionRow>,
    /// Rich interactive domain boards populated automatically from live reads.
    pub boards: crate::manage_boards::DomainBoards,
    /// Bridge doctor checks for Settings / disconnected banner.
    pub doctor_checks: Vec<Check>,
    pub doctor_running: bool,
    /// In-app BepInEx & FmAgent plugin setup steps (dry-run or live install).
    pub setup_running: bool,
    pub setup_outcome: Option<(bool, Result<Vec<fm_mcp::setup::Step>, String>)>,
    pub launch_option_copied: bool,
    /// Copy confirmation notice in the Result Viewer.
    pub copied_notice: bool,
    /// Search query in All Actions tab (kept in sync with the GPUI InputState).
    pub search_query: String,
}

impl Default for ManageView {
    fn default() -> Self {
        Self::new()
    }
}

impl ManageView {
    pub fn new() -> Self {
        let catalog = engine::catalog();
        let default_form = catalog
            .iter()
            .find(|a| a.name == "game_advance")
            .cloned()
            .map(ActionForm::new);
        Self {
            tab: ManageTab::Career,
            catalog,
            live: None,
            probing_live: false,
            form: default_form,
            running_action: None,
            next_run_id: 1,
            last_run: None,
            history: Vec::new(),
            inbox_messages: Vec::new(),
            selected_inbox: None,
            inbox_options: Vec::new(),
            boards: crate::manage_boards::DomainBoards::default(),
            doctor_checks: Vec::new(),
            doctor_running: false,
            setup_running: false,
            setup_outcome: None,
            launch_option_copied: false,
            copied_notice: false,
            search_query: String::new(),
        }
    }

    pub fn actions_for_tab(&self, tab: ManageTab) -> Vec<&ActionSpec> {
        let query = self.search_query.trim().to_ascii_lowercase();
        self.catalog
            .iter()
            .filter(|spec| match tab.domain() {
                Some(domain) => spec.domain == domain,
                None => {
                    if query.is_empty() {
                        true
                    } else {
                        spec.name.to_ascii_lowercase().contains(&query)
                            || spec.title.to_ascii_lowercase().contains(&query)
                            || spec.description.to_ascii_lowercase().contains(&query)
                            || spec.domain.label().to_ascii_lowercase().contains(&query)
                    }
                }
            })
            .collect()
    }

    pub fn select_action(&mut self, name: &str, prefill: Option<&Value>) -> bool {
        let Some(spec) = self.catalog.iter().find(|a| a.name == name).cloned() else {
            return false;
        };
        if self.tab != ManageTab::AllActions {
            self.tab = ManageTab::from_domain(spec.domain);
        }
        let mut form = ActionForm::new(spec);
        if let Some(args) = prefill {
            form.prefill(args);
        }
        self.form = Some(form);
        self.copied_notice = false;
        true
    }

    /// Jump to an action in its primary domain tab, prefilled with `args`.
    pub fn open_action_in_domain(&mut self, name: &str, prefill: Option<&Value>) -> bool {
        let Some(spec) = self.catalog.iter().find(|a| a.name == name).cloned() else {
            return false;
        };
        self.tab = ManageTab::from_domain(spec.domain);
        let mut form = ActionForm::new(spec);
        if let Some(args) = prefill {
            form.prefill(args);
        }
        self.form = Some(form);
        self.copied_notice = false;
        true
    }

    pub fn take_run_id(&mut self) -> u64 {
        let id = self.next_run_id;
        self.next_run_id += 1;
        id
    }

    /// Record a completed action and update specialized interactive caches (Inbox, Live State).
    pub fn record_run(&mut self, run: ActionRun) {
        self.running_action = None;
        self.copied_notice = false;
        if let Ok(val) = &run.outcome {
            self.boards.ingest(&run.action_name, val);
            match run.action_name.as_str() {
                "game_state" => {
                    let addr = fm_mcp::game::bridge::addr();
                    self.live = Some(LiveSnapshot::from_game_state(addr, val));
                }
                "game_inbox_list" => {
                    self.inbox_messages = parse_inbox_list(val);
                }
                "game_inbox_options" => {
                    self.inbox_options = parse_inbox_options(val);
                }
                _ => {}
            }
        }
        self.last_run = Some(run.clone());
        self.history.insert(0, run);
        if self.history.len() > MAX_HISTORY {
            self.history.truncate(MAX_HISTORY);
        }
    }

    /// Planned count from the most recent dry run of the currently open form's action, if any.
    pub fn current_planned_count(&self) -> Option<u64> {
        let form = self.form.as_ref()?;
        let last = self.last_run.as_ref()?;
        if last.action_name == form.spec.name && last.is_dry_run() {
            last.planned_count
        } else {
            None
        }
    }

    /// Human-readable live status badge label and whether the bridge is connected.
    pub fn connection_summary(&self) -> (String, bool) {
        if self.probing_live && self.live.is_none() {
            return (String::from("Checking live game bridge…"), false);
        }
        match &self.live {
            None => (String::from("Live bridge not checked yet"), false),
            Some(snap) if !snap.connected => (format!("Disconnected ({})", snap.addr), false),
            Some(snap) => {
                let mut parts = vec![String::from("Connected")];
                if let Some(phase) = &snap.phase {
                    parts.push(phase.replace('_', " "));
                }
                if let Some(flow) = &snap.flow_state {
                    parts.push(flow.clone());
                }
                if snap.is_live_match == Some(true) {
                    parts.push(String::from("Live match"));
                }
                (parts.join(" · "), true)
            }
        }
    }

    /// Backend badge text for an action spec.
    pub fn backend_label(backend: Backend) -> &'static str {
        match backend {
            Backend::GameBridge => "Live Game",
            Backend::SaveReader => "Save File",
            Backend::DesktopFallback => "Desktop",
            Backend::None => "App",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manage_view_catalog_populates_every_domain() {
        let view = ManageView::new();
        assert!(view.catalog.len() >= 100);
        for tab in ManageTab::ALL {
            if tab != ManageTab::AllActions {
                assert!(
                    !view.actions_for_tab(tab).is_empty(),
                    "tab {:?} had no actions",
                    tab
                );
            }
        }
    }

    #[test]
    fn action_form_validates_types_enums_and_attaches_apply_and_expect() {
        let spec = engine::action("game_tactics_set").unwrap();
        let mut form = ActionForm::new(spec);
        // formation is required
        assert!(form.build_arguments(false, None).is_err());

        form.set_text("formation", String::from("4-3-3"));
        form.set_text("mentality", String::from("invalid_value"));
        assert!(form.build_arguments(false, None).is_err());

        form.set_text("mentality", String::from("attacking"));
        let dry = form.build_arguments(false, None).unwrap();
        assert_eq!(dry["formation"], json!("4-3-3"));
        assert_eq!(dry["mentality"], json!("attacking"));
        assert_eq!(dry["apply"], json!(false));

        let applied = form.build_arguments(true, None).unwrap();
        assert_eq!(applied["apply"], json!(true));

        // Batch guard tool auto-attaches expect from planned_count on apply
        let reg = engine::action("game_squad_register").unwrap();
        let reg_form = ActionForm::new(reg);
        let reg_apply = reg_form.build_arguments(true, Some(24)).unwrap();
        assert_eq!(reg_apply["apply"], json!(true));
        assert_eq!(reg_apply["expect"], json!(24));
    }

    #[test]
    fn action_form_prefill_populates_strings_ints_and_booleans() {
        let spec = engine::action("game_advance").unwrap();
        let mut form = ActionForm::new(spec);
        form.prefill(&json!({"days_or_times": 10, "answer": "press_conference"}));
        let built = form.build_arguments(false, None).unwrap();
        assert_eq!(built["days_or_times"], json!(10));
        assert_eq!(built["answer"], json!("press_conference"));
        assert_eq!(built["apply"], json!(false));
    }

    #[test]
    fn parse_inbox_list_and_options_extract_interactive_rows() {
        let messages = parse_inbox_list(&json!({
            "messages": [
                {"index": 0, "title": "Transfer offer for Bah", "sender": {"name": "Arsenal"}, "read": false, "must_respond": true},
                {"index": 1, "title": "Training report", "read": true}
            ]
        }));
        assert_eq!(messages.len(), 2);
        assert!(messages[0].unread);
        assert!(messages[0].is_blocker);
        assert_eq!(messages[0].sender.as_deref(), Some("Arsenal"));
        assert!(!messages[1].unread);

        let options = parse_inbox_options(&json!({
            "options": [
                {"index": 0, "text": "Accept", "action_id": 6, "requires_confirmation": true},
                {"index": 1, "text": "Reject", "action_id": 7}
            ]
        }));
        assert_eq!(options.len(), 2);
        assert_eq!(options[0].label, "Accept");
        assert!(options[0].requires_confirmation);
    }

    #[test]
    fn format_result_separates_scalars_tables_and_nested_objects() {
        let formatted = format_result(&json!({
            "phase": "in_game",
            "count": 2,
            "players": [
                {"name": "Silva", "pos": "DC", "ca": 155},
                {"name": "Neves", "pos": "MC", "ca": 160}
            ],
            "budget": {"transfer": 50000000, "wage": 1200000}
        }));
        assert_eq!(formatted.scalars.len(), 2);
        assert_eq!(formatted.tables.len(), 1);
        assert_eq!(formatted.tables[0].columns, vec!["name", "pos", "ca"]);
        assert_eq!(formatted.tables[0].rows.len(), 2);
        assert_eq!(formatted.nested.len(), 1);
    }

    #[test]
    fn search_filter_narrows_all_actions_tab() {
        let mut view = ManageView::new();
        let total = view.actions_for_tab(ManageTab::AllActions).len();
        view.search_query = String::from("mentoring");
        let filtered = view.actions_for_tab(ManageTab::AllActions);
        assert!(!filtered.is_empty());
        assert!(filtered.len() < total);
        assert!(
            filtered
                .iter()
                .any(|spec| spec.name == "game_mentoring_manage")
        );
    }
}
