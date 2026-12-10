//! Window-free state, form validation and result formatting for the Manage workspace.

use fm_mcp::engine::{self, ActionDomain, ActionSpec, LiveSnapshot, ParamKind};
use fm_mcp::reply::{Backend, ToolError};
use fm_mcp::setup::Check;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const MAX_HISTORY: usize = 50;

macro_rules! manage_tabs {
    ($f:ident => ($fl:literal, $fs:literal, $fd:expr), $( $v:ident => ($l:literal, $s:literal, $d:expr) ),* $(,)?) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum ManageTab { #[default] $f, $( $v ),* }
        impl ManageTab {
            pub const ALL: [Self; 12] = [Self::$f, $( Self::$v ),*];
            pub fn label(self) -> &'static str { match self { Self::$f => $fl, $( Self::$v => $l ),* } }
            pub fn slug(self) -> &'static str { match self { Self::$f => $fs, $( Self::$v => $s ),* } }
            pub fn domain(self) -> Option<ActionDomain> { match self { Self::$f => $fd, $( Self::$v => $d ),* } }
            pub fn from_domain(domain: ActionDomain) -> Self { Self::ALL.into_iter().find(|t| t.domain() == Some(domain)).unwrap_or(Self::$f) }
        }
    };
}

manage_tabs! {
    Career => ("Career", "career", Some(ActionDomain::Career)),
    Inbox => ("Inbox", "inbox", Some(ActionDomain::Inbox)),
    Tactics => ("Tactics", "tactics", Some(ActionDomain::Tactics)),
    MatchDay => ("Match Day", "match-day", Some(ActionDomain::MatchDay)),
    Squad => ("Squad", "squad", Some(ActionDomain::Squad)),
    Recruitment => ("Recruitment", "recruitment", Some(ActionDomain::Recruitment)),
    Club => ("Club & Board", "club", Some(ActionDomain::Club)),
    Staff => ("Staff", "staff", Some(ActionDomain::Staff)),
    Training => ("Training", "training", Some(ActionDomain::Training)),
    SaveTools => ("Save Tools", "save-tools", Some(ActionDomain::SaveTools)),
    Diagnostics => ("Diagnostics", "diagnostics", Some(ActionDomain::Diagnostics)),
    AllActions => ("All Actions", "all-actions", None),
}

macro_rules! def_structs {
    ($( $(#[$m:meta])* pub struct $n:ident { $( pub $f:ident : $t:ty ),* $(,)? } )+) => {
        $( $(#[$m])* pub struct $n { $( pub $f: $t ),* } )+
    };
}

def_structs! {
    #[derive(Clone, Debug)] pub struct QuickShortcut { pub label: &'static str, pub action: &'static str, pub run_immediately: bool, pub default_args: Value }
    #[derive(Clone, Debug, PartialEq, Eq)] pub struct ActionFailure { pub code: String, pub message: String, pub next_step: String, pub retryable: bool }
    #[derive(Clone, Debug)] pub struct ActionRun { pub id: u64, pub action_name: String, pub action_title: String, pub arguments: Value, pub applied: bool, pub ms: f64, pub outcome: Result<Value, ActionFailure>, pub planned_count: Option<u64> }
    #[derive(Clone, Debug, PartialEq, Eq)] pub struct IncomingOfferBlocker { pub message_id: String, pub title: String }
    #[derive(Clone, Debug, PartialEq, Eq)] pub struct InboxMessageRow { pub index: i64, pub title: String, pub sender: Option<String>, pub date: Option<String>, pub unread: bool, pub has_options: bool, pub is_blocker: bool }
    #[derive(Clone, Debug, PartialEq, Eq)] pub struct InboxOptionRow { pub index: i64, pub label: String, pub action_id: Option<i64>, pub requires_confirmation: bool }
    #[derive(Clone, Debug, PartialEq, Eq)] pub struct ResultTable { pub title: String, pub columns: Vec<String>, pub rows: Vec<Vec<String>>, pub total_rows: usize }
    #[derive(Clone, Debug, Default)] pub struct FormattedResult { pub scalars: Vec<(String, String)>, pub tables: Vec<ResultTable>, pub lists: Vec<(String, Vec<String>)>, pub nested: Vec<(String, Vec<(String, String)>)> }
    #[derive(Clone, Debug)] pub struct ActionForm { pub spec: ActionSpec, pub text_values: HashMap<String, String>, pub bool_values: HashMap<String, Option<bool>>, pub validation_error: Option<String> }
    #[derive(Clone, Debug, PartialEq, Eq)] pub struct JournalItem { pub path: PathBuf, pub file_name: String, pub timestamp: String, pub source_name: String, pub output_path: PathBuf, pub output_name: String, pub output_exists: bool, pub edit_count: usize, pub sample_fields: Vec<String> }
    pub struct ManageView { pub tab: ManageTab, pub catalog: Vec<ActionSpec>, pub live: Option<LiveSnapshot>, pub probing_live: bool, pub form: Option<ActionForm>, pub running_action: Option<String>, pub next_run_id: u64, pub runner_floor: u64, pub last_run: Option<ActionRun>, pub preview_id: Option<u64>, pub incoming_offer: Option<IncomingOfferBlocker>, pub history: Vec<ActionRun>, pub recent_tools: Vec<&'static str>, pub inbox_messages: Vec<InboxMessageRow>, pub selected_inbox: Option<i64>, pub inbox_options: Vec<InboxOptionRow>, pub boards: crate::manage_boards::DomainBoards, pub doctor_checks: Vec<Check>, pub doctor_running: bool, pub setup_running: bool, pub setup_outcome: Option<(bool, Result<Vec<fm_mcp::setup::Step>, String>)>, pub launch_option_copied: bool, pub copied_notice: bool, pub search_query: String }
}

impl QuickShortcut {
    pub fn read(label: &'static str, action: &'static str) -> Self {
        Self::read_with(label, action, json!({}))
    }
    pub fn read_with(label: &'static str, action: &'static str, default_args: Value) -> Self {
        Self {
            label,
            action,
            run_immediately: true,
            default_args,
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

macro_rules! shortcut_table {
    ($( $tab:ident => [ $( $kind:ident($l:literal, $a:literal $(, $args:tt)?) ),* $(,)? ] ),* $(,)?) => {
        pub fn shortcuts_for(tab: ManageTab) -> Vec<QuickShortcut> {
            match tab {
                $( ManageTab::$tab => vec![ $( shortcut_table!(@item $kind, $l, $a $(, $args)?) ),* ], )*
                ManageTab::AllActions => Vec::new(),
            }
        }
    };
    (@item r, $l:literal, $a:literal) => { QuickShortcut::read($l, $a) };
    (@item rw, $l:literal, $a:literal, $args:tt) => { QuickShortcut::read_with($l, $a, json!($args)) };
    (@item o, $l:literal, $a:literal) => { QuickShortcut::open($l, $a) };
}

shortcut_table! {
    Career => [r("Check Game State", "game_state"), r("Next Match", "save_next_match"), r("Job Market", "game_job_market_read"), r("My Contract", "game_career_manage"), o("Advance Time", "game_advance"), o("Go on Holiday", "game_holiday_go"), o("Arrange Friendly", "game_friendly_arrange"), o("Save As…", "game_save_as"), o("Load Save…", "game_load_save"), o("New Career", "game_new_career")],
    Inbox => [r("Refresh Inbox", "game_inbox_list"), rw("Inbox + Details", "game_inbox_list", {"detail": true, "sender": true}), o("View Message & Advice", "game_inbox_view"), o("Reply to Message", "game_inbox_respond"), o("Apply Staff Advice", "game_advice_apply"), o("Team Meeting", "game_meeting"), o("Press Conference", "game_press_conference")],
    Tactics => [r("Tactic Effectiveness", "game_tactic_effectiveness_read"), r("Tactical Roles", "game_roles_read"), r("Team Instructions", "game_team_instructions_read"), r("Opposition Instructions", "game_opposition_instructions_read"), r("Data Hub", "game_data_hub_read"), r("Opposition Report", "game_opposition_report_read"), r("Stored Tactics (Save)", "save_tactics_read"), o("Set Formation/Mentality", "game_tactics_set"), o("Set Role", "game_role_set"), o("Set Pieces Routine", "game_set_piece_routine"), o("Set Piece Priorities", "game_set_piece_priorities"), o("Penalty Takers", "game_penalties_manage")],
    MatchDay => [r("Team Sheet", "game_team_sheet"), r("Read Lineup", "game_lineup_read"), r("Live Match Stats", "game_match_stats_read"), r("Match Report", "game_match_report_read"), r("Match Depth (Save)", "save_match_depth_read"), o("Quick Pick XI", "game_quick_pick"), o("Set Lineup Slot", "game_lineup_set"), o("Play Match", "game_match_play"), o("Team Talk", "game_team_talk"), o("Live Substitution", "game_match_sub"), o("Live Tactics", "game_match_tactics"), o("Touchline Shout", "game_match_shout")],
    Squad => [r("Squad Dynamics", "game_squad_dynamics_read"), r("Medical Centre", "game_medical_read"), r("Promises", "game_promises_read"), r("Captains", "game_captains_manage"), r("Squad Planner", "game_squad_planner_read"), r("Internationals", "game_internationals_read"), r("Discipline", "game_discipline_read"), r("Youth Intake", "game_youth_candidates_read"), o("Register Squad", "game_squad_register"), o("Squad Numbers", "game_squad_numbers_set"), o("Talk to Player", "game_player_talk"), o("Move Squad / Affiliate", "game_squad_move_player"), o("Player Actions Menu", "game_player_action")],
    Recruitment => [r("Scout Reports", "game_recruitment_read"), r("Scouting & Focuses", "game_scouting_read"), r("Live Shortlist", "game_shortlist_read"), r("Transfer Activity", "game_transfer_activity_read"), r("Transfer Clauses", "game_transfer_clauses_read"), r("Transfer History", "game_transfer_history_read"), r("League Stat Rankings", "save_competition_rankings"), o("Player Live Report", "game_player_read"), o("Make Transfer / Loan Offer", "game_transfer_offer"), o("Negotiate Contract", "game_contract_negotiate"), o("Answer Incoming Offer", "game_trade_offer"), o("Offer via TransferRoom", "game_player_offer_to_clubs"), o("Transfer Status", "game_transfer_status")],
    Club => [r("Club Vision", "game_club_vision_read"), r("Board Requests", "game_board_requests"), r("Facilities & Affiliates", "game_club_facilities_read"), r("League Standings", "game_standings_read"), r("Supporters", "game_supporters_read"), r("Monthly Finances (Save)", "save_finances_read"), o("Adjust Budget", "game_budget_adjust"), o("Make Board Request", "game_board_request_make"), o("Read Club Values", "game_club_values")],
    Staff => [r("Club Staff (Save)", "save_staff_list"), r("Responsibilities", "game_staff_responsibilities_read"), o("Toggle Responsibility", "game_staff_responsibilities_set"), o("Assign Responsibility", "game_staff_responsibility_assign"), o("Place Job Advert", "game_staff_advert_place"), o("Hire Staff", "game_staff_hire"), o("Dismiss Staff", "game_staff_dismiss"), o("Search Staff (Save)", "save_staff_search")],
    Training => [r("Training Overview (Save)", "save_training_read"), r("Training Intensity", "game_training_intensity_read"), r("Individual Training", "game_individual_training_read"), r("Mentoring Groups", "game_mentoring_manage"), o("Set Training Intensity", "game_training_intensity_set"), o("Edit Weekly Schedule", "game_training_schedule_set"), o("Set Individual Training", "game_individual_training_set"), o("Set Mentoring Members", "game_mentoring_group_set")],
    SaveTools => [r("List Saves", "save_list"), r("List Native Tables", "save_tables_list"), r("Writable Fields & Presets", "save_presets_list"), r("Catalog Snapshots", "save_catalog_list"), o("Search Transfer Targets", "save_transfers_search"), o("Analyze Squad (Save)", "save_squad_analyze"), o("Youth & Loans (Save)", "save_youth_and_loans_list")],
    Diagnostics => [r("Server Status", "server_status"), r("Game UI Tree", "game_ui_tree"), o("Find UI Controls", "game_ui_find"), o("Event Log", "game_event_log"), o("Inspect Reference Fields", "game_debug_reference_fields"), o("Inspect Inbox Fields", "game_debug_inbox_fields")],
}

/// Native board buttons either populate the existing schema form or submit it with apply=false.
/// There is intentionally no board-level execution path that accepts apply=true.
pub struct LiveControl {
    pub id: &'static str,
    pub label: [&'static str; 2],
    pub tool: &'static str,
    pub args: Value,
    pub submit: bool,
}

pub struct LivePanel {
    pub id: &'static str,
    pub title: [&'static str; 2],
    pub description: Option<[&'static str; 2]>,
    pub commands: Vec<LiveControl>,
    // Tool names and headings for independent results (e.g. don't replace the club directory
    // with an unrelated recruitment search).
    pub reports: &'static [(&'static str, [&'static str; 2])],
}

pub fn live_panels(tab: ManageTab) -> Vec<LivePanel> {
    let cmd = |id, label, tool, args, submit| LiveControl {
        id,
        label,
        tool,
        args,
        submit,
    };
    let meetings = || LivePanel {
        id: "board-live-meetings",
        title: ["Meetings & advance", "Reuniões e avanço"],
        description: None,
        commands: vec![
            cmd(
                "live-meeting-options",
                ["Read options", "Ler opções"],
                "game_meeting",
                json!({"list_only":true}),
                true,
            ),
            cmd(
                "live-meeting-prepare",
                ["Prepare responses…", "Preparar respostas…"],
                "game_meeting",
                json!({}),
                false,
            ),
            cmd(
                "live-advance-preview",
                ["Preview one Continue", "Pré-visualizar um avanço"],
                "game_advance",
                json!({"days_or_times":1,"answer":"none"}),
                true,
            ),
        ],
        reports: &[
            ("game_meeting", ["Meeting", "Reunião"]),
            ("game_advance", ["Advance", "Avanço"]),
        ],
    };
    match tab {
        ManageTab::Career => vec![
            LivePanel {
                id: "board-live-language",
                title: ["Game language", "Idioma do jogo"],
                description: None,
                commands: vec![
                    cmd(
                        "live-language-pt",
                        ["Preview PT", "Pré-visualizar PT"],
                        "game_preferences_set",
                        json!({"language":"portuguese"}),
                        true,
                    ),
                    cmd(
                        "live-language-en",
                        ["Preview EN", "Pré-visualizar EN"],
                        "game_preferences_set",
                        json!({"language":"english"}),
                        true,
                    ),
                ],
                reports: &[("game_preferences_set", ["Language", "Idioma"])],
            },
            LivePanel {
                id: "board-career-national",
                title: ["Career & national actions", "Carreira e seleção"],
                description: Some([
                    "Read the national pool and staff adverts, or prepare a tactic slot or cup draw action.",
                    "Consulta a bolsa da seleção e os anúncios de técnicos ou prepara uma ação tática ou de sorteio.",
                ]),
                commands: vec![
                    cmd(
                        "career-national-pool",
                        ["National pool", "Bolsa da seleção"],
                        "game_national_pool_read",
                        json!({}),
                        true,
                    ),
                    cmd(
                        "career-staff-adverts",
                        ["Staff adverts", "Anúncios de técnicos"],
                        "game_staff_adverts_manage",
                        json!({"action":"list"}),
                        true,
                    ),
                    cmd(
                        "career-tactic-slots",
                        ["Tactic slots", "Opções táticas"],
                        "game_tactic_slot_manage",
                        json!({}),
                        false,
                    ),
                    cmd(
                        "career-cup-draw",
                        ["Cup draw", "Sorteio da taça"],
                        "game_cup_draw",
                        json!({}),
                        false,
                    ),
                ],
                reports: &[],
            },
            meetings(),
        ],
        ManageTab::Inbox => vec![meetings()],
        ManageTab::Staff => vec![LivePanel {
            id: "board-live-staff",
            title: [
                "Staff live · visible rows",
                "Equipa técnica · linhas visíveis",
            ],
            description: None,
            commands: vec![
                cmd(
                    "live-staff-directory",
                    ["Read directory", "Ler diretório"],
                    "game_staff_read",
                    json!({}),
                    true,
                ),
                cmd(
                    "live-staff-search",
                    ["Search staff…", "Pesquisar técnicos…"],
                    "game_staff_search",
                    json!({}),
                    false,
                ),
            ],
            reports: &[
                ("game_staff_read", ["Club directory", "Diretório do clube"]),
                (
                    "game_staff_search",
                    ["Staff search", "Pesquisa de técnicos"],
                ),
            ],
        }],
        ManageTab::Recruitment => vec![LivePanel {
            id: "board-live-player-search",
            title: ["Live player search", "Pesquisa de jogadores em direto"],
            description: None,
            commands: vec![
                cmd(
                    "live-players-current",
                    ["Read current search", "Ler pesquisa atual"],
                    "game_player_search",
                    json!({}),
                    true,
                ),
                cmd(
                    "live-player-filter",
                    ["Choose filters…", "Escolher filtros…"],
                    "game_player_search",
                    json!({}),
                    false,
                ),
            ],
            reports: &[(
                "game_player_search",
                ["Visible players", "Jogadores visíveis"],
            )],
        }],
        ManageTab::Squad => vec![
            LivePanel {
                id: "board-live-internationals",
                title: ["International call-ups", "Convocatórias internacionais"],
                description: None,
                commands: vec![
                    cmd(
                        "live-international-read",
                        ["Read call-ups", "Ler convocatórias"],
                        "game_internationals_read",
                        json!({}),
                        true,
                    ),
                    cmd(
                        "live-international-instructions",
                        ["Player instructions…", "Instruções de jogador…"],
                        "game_internationals_manage",
                        json!({}),
                        false,
                    ),
                ],
                reports: &[
                    ("game_internationals_read", ["Called up", "Convocados"]),
                    (
                        "game_internationals_manage",
                        ["Player instructions", "Instruções de jogador"],
                    ),
                ],
            },
            LivePanel {
                id: "board-live-youth",
                title: ["Youth intake", "Camadas jovens"],
                description: None,
                commands: vec![cmd(
                    "live-youth-read",
                    ["Read youth intake", "Ler captação"],
                    "game_youth_candidates_read",
                    json!({}),
                    true,
                )],
                reports: &[("game_youth_candidates_read", ["Intake", "Captação"])],
            },
        ],
        _ => Vec::new(),
    }
}

impl From<ToolError> for ActionFailure {
    fn from(e: ToolError) -> Self {
        let code = serde_json::to_value(e.code)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| format!("{:?}", e.code));
        Self {
            code,
            message: e.message,
            next_step: e.next_step,
            retryable: e.retryable,
        }
    }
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
            .and_then(|v| v["planned_count"].as_u64());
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
    /// Serialize only on a clipboard request, not on every render of a large report.
    pub fn clipboard_json(&self) -> serde_json::Result<String> {
        match &self.outcome {
            Ok(value) => serde_json::to_string_pretty(value),
            Err(error) => serde_json::to_string_pretty(&json!({"error": {
                "code": error.code, "message": error.message,
                "next_step": error.next_step, "retryable": error.retryable,
            }})),
        }
    }
    pub fn is_dry_run(&self) -> bool {
        self.outcome.is_ok()
            && self.arguments["apply"] != true
            && fm_mcp::engine::requires_apply(&self.action_name, &self.arguments)
    }
    pub fn summary_line(&self) -> String {
        let val = match &self.outcome {
            Ok(v) => v,
            Err(e) => return format!("{}: {}", e.code, e.message),
        };
        let lead = if self.is_dry_run() {
            match self.planned_count {
                Some(n) => format!("Preview (dry run) · {n} planned item(s)"),
                None => "Preview (dry run)".into(),
            }
        } else if let Some(m) = first_str(val, "summary status flow_state phase") {
            m.into()
        } else if let Some(n) = val["count"].as_u64() {
            format!("{n} item(s)")
        } else {
            if self.applied { "Applied" } else { "Done" }.into()
        };
        format!("{lead} · {:.0} ms", self.ms)
    }
}

fn first_str<'a>(v: &'a Value, keys: &str) -> Option<&'a str> {
    keys.split(' ').find_map(|k| v[k].as_str())
}
fn first_bool(v: &Value, keys: &str) -> Option<bool> {
    keys.split(' ').find_map(|k| v[k].as_bool())
}

pub fn parse_inbox_list(value: &Value) -> Vec<InboxMessageRow> {
    let items = value["messages"].as_array().or_else(|| value.as_array());
    items.map_or_else(Vec::new, |xs| {
        xs.iter()
            .enumerate()
            .map(|(fb, it)| InboxMessageRow {
                index: it["index"].as_i64().unwrap_or(fb as i64),
                title: first_str(it, "title subject headline")
                    .unwrap_or("(Untitled message)")
                    .into(),
                sender: it["sender"]
                    .as_str()
                    .or_else(|| it["sender"]["name"].as_str())
                    .or_else(|| it["sender_name"].as_str())
                    .map(str::to_owned),
                date: first_str(it, "date time").map(str::to_owned),
                unread: it["read"]
                    .as_bool()
                    .map(|r| !r)
                    .or_else(|| it["unread"].as_bool())
                    .unwrap_or(false),
                has_options: first_bool(it, "has_options must_respond").unwrap_or(false)
                    || it["options_count"].as_u64().is_some_and(|c| c > 0),
                is_blocker: first_bool(it, "must_respond is_blocker blocking").unwrap_or(false),
            })
            .collect()
    })
}

pub fn parse_inbox_options(value: &Value) -> Vec<InboxOptionRow> {
    let items = value["options"].as_array().or_else(|| value.as_array());
    items.map_or_else(Vec::new, |xs| {
        xs.iter()
            .enumerate()
            .map(|(fb, it)| InboxOptionRow {
                index: it["index"]
                    .as_i64()
                    .or_else(|| it["option_index"].as_i64())
                    .unwrap_or(fb as i64),
                label: first_str(it, "text label name").unwrap_or("Option").into(),
                action_id: it["action_id"].as_i64(),
                requires_confirmation: first_bool(it, "requires_confirmation confirmation")
                    .unwrap_or(false),
            })
            .collect()
    })
}

const MAX_RESULT_TABLE_ROWS: usize = 60;
const MAX_RESULT_TABLE_COLS: usize = 8;

pub fn format_result(value: &Value) -> FormattedResult {
    let mut out = FormattedResult::default();
    let Some(obj) = value.as_object() else {
        out.scalars.push(("Value".into(), scalar_text(value)));
        return out;
    };
    for (k, v) in obj {
        match v {
            Value::Array(xs) if xs.is_empty() => out.scalars.push((k.clone(), "0 items".into())),
            Value::Array(xs) if xs.iter().all(Value::is_object) => {
                let mut columns = Vec::new();
                for ck in xs
                    .iter()
                    .take(10)
                    .filter_map(Value::as_object)
                    .flat_map(|m| m.keys())
                {
                    if !columns.contains(ck) && columns.len() < MAX_RESULT_TABLE_COLS {
                        columns.push(ck.clone());
                    }
                }
                let rows = xs
                    .iter()
                    .take(MAX_RESULT_TABLE_ROWS)
                    .map(|it| {
                        columns
                            .iter()
                            .map(|c| it.get(c).map_or_else(|| "—".into(), scalar_text))
                            .collect()
                    })
                    .collect();
                out.tables.push(ResultTable {
                    title: k.clone(),
                    columns,
                    rows,
                    total_rows: xs.len(),
                });
            }
            Value::Array(xs) => {
                let list = xs
                    .iter()
                    .take(MAX_RESULT_TABLE_ROWS)
                    .map(scalar_text)
                    .collect();
                out.lists.push((k.clone(), list));
            }
            Value::Object(m) => {
                let pairs = m
                    .iter()
                    .map(|(sk, sv)| (sk.clone(), scalar_text(sv)))
                    .collect();
                out.nested.push((k.clone(), pairs));
            }
            _ => out.scalars.push((k.clone(), scalar_text(v))),
        }
    }
    out
}

fn scalar_text(val: &Value) -> String {
    match val {
        Value::Null => "—".into(),
        Value::Bool(b) => if *b { "Yes" } else { "No" }.into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) if s.len() > 260 => {
            format!("{}…", s.chars().take(260).collect::<String>())
        }
        Value::String(s) => s.clone(),
        Value::Array(xs) => format!("[{} items]", xs.len()),
        Value::Object(m) => format!("{{{} fields}}", m.len()),
    }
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
    pub fn prefill(&mut self, args: &Value) {
        let Some(map) = args.as_object() else { return };
        for p in &self.spec.params {
            let Some(v) = map.get(&p.name) else { continue };
            let text = match &p.kind {
                ParamKind::Boolean => {
                    self.bool_values.insert(p.name.clone(), v.as_bool());
                    None
                }
                ParamKind::String | ParamKind::Enum(_) => v.as_str().map(str::to_owned),
                ParamKind::Integer { .. } | ParamKind::Number => v
                    .as_i64()
                    .map(|n| n.to_string())
                    .or_else(|| v.as_f64().map(|n| n.to_string())),
                ParamKind::Json => Some(v.to_string()),
            };
            if let Some(s) = text {
                self.text_values.insert(p.name.clone(), s);
            }
        }
        self.validation_error = None;
    }
    pub fn set_text(&mut self, name: &str, value: String) {
        if value.is_empty() {
            self.text_values.remove(name);
        } else {
            self.text_values.insert(name.into(), value);
        }
        self.validation_error = None;
    }
    pub fn set_bool(&mut self, name: &str, value: Option<bool>) {
        self.bool_values.insert(name.into(), value);
        self.validation_error = None;
    }
    pub fn clear(&mut self) {
        self.text_values.clear();
        self.bool_values.clear();
        self.validation_error = None;
    }
    pub fn build_arguments(
        &self,
        apply: bool,
        planned_count: Option<u64>,
    ) -> Result<Value, String> {
        let mut map = Map::new();
        for p in &self.spec.params {
            let name = &p.name;
            let val = if matches!(p.kind, ParamKind::Boolean) {
                match self.bool_values.get(name).copied().flatten() {
                    Some(b) => Value::Bool(b),
                    None if p.required => return Err(format!("{name} is required.")),
                    None => continue,
                }
            } else {
                let raw = self.text_values.get(name).map_or("", String::as_str).trim();
                if raw.is_empty() {
                    if p.required {
                        return Err(format!("{name} is required."));
                    }
                    continue;
                }
                match &p.kind {
                    ParamKind::String => Value::String(raw.into()),
                    ParamKind::Enum(a) if a.iter().any(|o| o == raw) => Value::String(raw.into()),
                    ParamKind::Enum(a) => {
                        return Err(format!("{name} must be one of: {}.", a.join(", ")));
                    }
                    ParamKind::Integer { minimum, maximum } => {
                        let n: i64 = raw
                            .parse()
                            .map_err(|_| format!("{name} must be a whole number."))?;
                        if let Some(m) = (*minimum).filter(|&m| n < m) {
                            return Err(format!("{name} must be at least {m}."));
                        }
                        if let Some(m) = (*maximum).filter(|&m| n > m) {
                            return Err(format!("{name} must be at most {m}."));
                        }
                        json!(n)
                    }
                    ParamKind::Number => {
                        let n: f64 = raw
                            .parse()
                            .map_err(|_| format!("{name} must be a number."))?;
                        n.is_finite()
                            .then(|| json!(n))
                            .ok_or_else(|| format!("{name} must be a finite number."))?
                    }
                    ParamKind::Json => serde_json::from_str(raw)
                        .map_err(|e| format!("{name} must be valid JSON ({e})."))?,
                    ParamKind::Boolean => unreachable!(),
                }
            };
            map.insert(name.clone(), val);
        }
        if !self.spec.read_only {
            map.insert("apply".into(), Value::Bool(apply));
            if apply
                && self.spec.has_expect_guard
                && !map.contains_key("expect")
                && let Some(c) = planned_count
            {
                map.insert("expect".into(), json!(c));
            }
        }
        Ok(Value::Object(map))
    }
}

pub fn list_journals(catalog_path: &Path) -> Vec<JournalItem> {
    let folder = catalog_path
        .parent()
        .map_or_else(|| PathBuf::from("edits"), |p| p.join("edits"));
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return vec![];
    };
    let fname = |p: &Path, fb: &str| {
        p.file_name()
            .map_or_else(|| fb.into(), |n| n.to_string_lossy().into_owned())
    };
    let mut items: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                return None;
            }
            let j = fm_core::patch::Journal::read(&path).ok()?;
            let out = PathBuf::from(&j.header.output);
            let mut fields = Vec::new();
            for ed in &j.edits {
                if !fields.contains(&ed.field) && fields.len() < 4 {
                    fields.push(ed.field.clone());
                }
            }
            Some(JournalItem {
                file_name: fname(&path, ""),
                path,
                timestamp: j.header.timestamp,
                source_name: fname(Path::new(&j.header.source), &j.header.source),
                output_exists: out.is_file(),
                output_name: fname(&out, &j.header.output),
                output_path: out,
                edit_count: j.edits.len(),
                sample_fields: fields,
            })
        })
        .collect();
    items.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    items
}

impl Default for ManageView {
    fn default() -> Self {
        Self::new()
    }
}

impl ManageView {
    pub fn new() -> Self {
        let catalog = engine::catalog();
        let form = catalog
            .iter()
            .find(|a| a.name == "game_advance")
            .cloned()
            .map(ActionForm::new);
        Self {
            tab: ManageTab::Career,
            catalog,
            live: None,
            probing_live: false,
            form,
            running_action: None,
            next_run_id: 1,
            runner_floor: 0,
            last_run: None,
            preview_id: None,
            incoming_offer: None,
            history: vec![],
            recent_tools: Vec::new(),
            inbox_messages: vec![],
            selected_inbox: None,
            inbox_options: vec![],
            boards: Default::default(),
            doctor_checks: vec![],
            doctor_running: false,
            setup_running: false,
            setup_outcome: None,
            launch_option_copied: false,
            copied_notice: false,
            search_query: String::new(),
        }
    }
    pub fn actions_for_tab(&self, tab: ManageTab) -> Vec<&ActionSpec> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let has = |t: &str| t.to_ascii_lowercase().contains(&q);
        self.catalog
            .iter()
            .filter(|s| match tab.domain() {
                Some(d) => s.domain == d,
                None => {
                    q.is_empty()
                        || has(&s.name)
                        || has(&s.title)
                        || has(&s.description)
                        || has(s.domain.label())
                }
            })
            .collect()
    }
    fn open_action(&mut self, name: &str, prefill: Option<&Value>, force_domain: bool) -> bool {
        let Some(spec) = self.catalog.iter().find(|a| a.name == name).cloned() else {
            return false;
        };
        if force_domain || self.tab != ManageTab::AllActions {
            self.tab = ManageTab::from_domain(spec.domain);
        }
        let mut form = ActionForm::new(spec);
        if let Some(args) = prefill {
            form.prefill(args);
        }
        (self.form, self.copied_notice) = (Some(form), false);
        true
    }
    pub fn select_action(&mut self, name: &str, prefill: Option<&Value>) -> bool {
        self.open_action(name, prefill, false)
    }
    pub fn open_action_in_domain(&mut self, name: &str, prefill: Option<&Value>) -> bool {
        self.open_action(name, prefill, true)
    }
    pub fn begin_runner_visit(&mut self) {
        self.preview_id = None;
        self.last_run = None;
        self.runner_floor = self.next_run_id;
    }

    pub fn take_run_id(&mut self) -> u64 {
        let id = self.next_run_id;
        self.next_run_id += 1;
        id
    }
    pub fn record_run(&mut self, run: ActionRun) {
        // Keep only tool identifiers, never arguments or previous Apply authority. This small
        // session MRU is independent of the history limit (many repeats must not evict four tools).
        if let Some(spec) = self.catalog.iter().find(|f| f.name == run.action_name) {
            self.recent_tools.retain(|name| *name != spec.name);
            self.recent_tools.insert(0, spec.name);
            self.recent_tools.truncate(5);
        }
        (self.running_action, self.copied_notice) = (None, false);
        if let Ok(val) = &run.outcome {
            self.boards.ingest(&run.action_name, val);
            match run.action_name.as_str() {
                "game_state" => {
                    self.live = Some(LiveSnapshot::from_game_state(
                        fm_mcp::game::bridge::addr(),
                        val,
                    ))
                }
                "game_advance" if run.applied => {
                    let blocker = &val["blocker"];
                    self.incoming_offer = (blocker["tool"] == "game_trade_offer")
                        .then(|| {
                            Some(IncomingOfferBlocker {
                                message_id: blocker["id"].as_str()?.to_owned(),
                                title: blocker["title"].as_str()?.to_owned(),
                            })
                        })
                        .flatten();
                }
                "game_load_career" | "game_load_save" | "game_continue" if run.applied => {
                    self.incoming_offer = None;
                    if matches!(
                        run.action_name.as_str(),
                        "game_load_career" | "game_load_save"
                    ) {
                        self.boards.live_results.clear();
                    }
                }
                "game_trade_offer"
                    if run.applied
                        && matches!(
                            run.arguments["action"].as_str(),
                            Some("accept" | "reject" | "counter")
                        )
                        && self.incoming_offer.as_ref().is_some_and(|offer| {
                            run.arguments["message_id"] == offer.message_id
                        }) =>
                {
                    self.incoming_offer = None;
                }
                "game_inbox_list" => self.inbox_messages = parse_inbox_list(val),
                "game_inbox_options" => self.inbox_options = parse_inbox_options(val),
                _ => {}
            }
        }
        // A preview launched before the runner was reopened still belongs in history,
        // but even identical arguments must not make it the new visit's Apply authority.
        if run.id >= self.runner_floor {
            self.preview_id = run.is_dry_run().then_some(run.id);
            self.last_run = Some(run.clone());
        }
        self.history.insert(0, run);
        self.history.truncate(MAX_HISTORY);
    }
    pub fn displayed_run(&self) -> Option<&ActionRun> {
        let run = self.last_run.as_ref()?;
        // Never present a late result of another tool as the selected runner's output.
        if self.tab == ManageTab::AllActions
            && !self
                .form
                .as_ref()
                .is_some_and(|f| f.spec.name == run.action_name)
        {
            return None;
        }
        Some(run)
    }
    pub fn current_preview(&self) -> Option<&ActionRun> {
        let (form, last) = (self.form.as_ref()?, self.last_run.as_ref()?);
        if self.preview_id != Some(last.id) || last.action_name != form.spec.name {
            return None;
        }
        let current = form.build_arguments(false, None).ok()?;
        let mut previewed = last.arguments.clone();
        previewed
            .as_object_mut()?
            .insert("apply".into(), json!(false));
        (current == previewed).then_some(last)
    }
    #[cfg(test)]
    pub fn connection_summary(&self) -> (String, bool) {
        self.connection_summary_in(crate::i18n::Language::English)
    }
    pub fn connection_summary_in(&self, lang: crate::i18n::Language) -> (String, bool) {
        use crate::i18n::Language as L;
        if self.probing_live && self.live.is_none() {
            return (
                match lang {
                    L::English => "Checking live game bridge…",
                    L::Portuguese => "A verificar a ligação ao jogo…",
                }
                .into(),
                false,
            );
        }
        match &self.live {
            None => (
                match lang {
                    L::English => "Live bridge not checked yet",
                    L::Portuguese => "Ligação ao jogo ainda não verificada",
                }
                .into(),
                false,
            ),
            Some(s) if !s.connected => (
                match lang {
                    L::English => format!("Disconnected ({})", s.addr),
                    L::Portuguese => format!("Desligado ({})", s.addr),
                },
                false,
            ),
            Some(s) => {
                let connected = match lang {
                    L::English => "Connected",
                    L::Portuguese => "Ligado",
                };
                let live_match = match lang {
                    L::English => "Live match",
                    L::Portuguese => "Jogo em direto",
                };
                let parts: Vec<String> = [
                    Some(connected.into()),
                    s.phase.as_ref().map(|p| p.replace('_', " ")),
                    s.flow_state.clone(),
                    (s.is_live_match == Some(true)).then(|| live_match.into()),
                ]
                .into_iter()
                .flatten()
                .collect();
                (parts.join(" · "), true)
            }
        }
    }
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
        // A mentality-only request leaves the formation out.
        form.set_text("mentality", "attacking".into());
        let mentality_only = form.build_arguments(false, None).unwrap();
        assert_eq!(mentality_only["mentality"], "attacking");
        assert!(mentality_only.get("formation").is_none());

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
