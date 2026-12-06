//! Window-free parsers for rich interactive domain boards inside the Manage workspace.
//!
//! Each parser turns a verified `fm_mcp::engine` JSON reply into compact, strongly typed display
//! structs so the UI renders interactive Football Manager boards (Inbox + Advice, Team Sheet,
//! Live Match, Tactics & Roles, Recruitment & Contracts, Captains & Planner, Standings & Board,
//! Job Market, Staff Responsibilities, Training & Mentoring) with direct follow-up actions.

use serde_json::Value;

/// Parsed detail view of one inbox message (`game_inbox_view`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxDetailBoard {
    pub index: i64,
    pub title: String,
    pub sender: Option<String>,
    pub body: Option<String>,
    pub actions: Vec<String>,
    pub advice_items: Vec<AdviceItemRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdviceItemRow {
    pub index: usize,
    pub topic: Option<String>,
    pub group: String,
    pub subject: String,
    pub advice: Option<String>,
    pub action: Option<String>,
    pub done: Option<String>,
}

/// Parsed team sheet (`game_team_sheet`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamSheetBoard {
    pub complete: bool,
    pub pitch: Vec<SheetPlayerRow>,
    pub bench: Vec<SheetPlayerRow>,
    pub left_out: Vec<SheetPlayerRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetPlayerRow {
    pub selection_index: Option<i64>,
    pub slot: Option<String>,
    pub roles: Vec<String>,
    pub shirt: Option<u32>,
    pub name: String,
    pub positions: Option<String>,
    pub flag: Option<String>,
    pub rating: Option<String>,
}

/// Parsed live match state (`game_match_stats_read`, `game_team_talk`, `game_match_shout`,
/// `game_press_conference`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchLiveBoard {
    pub clock: Option<String>,
    pub home_team: Option<String>,
    pub away_team: Option<String>,
    pub score: Option<String>,
    pub mentality: Option<String>,
    pub xg_home: Option<String>,
    pub xg_away: Option<String>,
    pub dugout_advice: Option<String>,
    pub team_talk_statements: Vec<TalkStatementRow>,
    pub shouts: Vec<String>,
    pub press_question: Option<String>,
    pub press_choices: Vec<PressChoiceRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TalkStatementRow {
    pub index: usize,
    pub text: String,
    pub recommended: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PressChoiceRow {
    pub index: usize,
    pub text: String,
}

/// Parsed tactics & effectiveness (`game_tactic_effectiveness_read` and `game_roles_read`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TacticsBoard {
    pub tactic_slots: Vec<TacticSlotSummary>,
    pub overall: Option<String>,
    pub understanding: Option<String>,
    pub player_ability: Option<String>,
    pub buy_in: Option<String>,
    pub next_match: Option<String>,
    pub warnings: Vec<String>,
    pub slots: Vec<TacticPlayerSlotRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticSlotSummary {
    pub slot: u64,
    pub name: Option<String>,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticPlayerSlotRow {
    pub slot: i64,
    pub position: Option<String>,
    pub player: Option<String>,
    pub ip_role: Option<String>,
    pub oop_role: Option<String>,
    pub stars: Option<String>,
}

/// Parsed recruitment / shortlist / contract / incoming offer state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecruitmentBoard {
    pub players: Vec<ScoutPlayerRow>,
    pub list_kind: &'static str,
    pub contract: Option<ContractBoard>,
    pub incoming_offer: Option<IncomingOfferBoard>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoutPlayerRow {
    pub name: String,
    pub age: Option<u32>,
    pub club: Option<String>,
    pub position: Option<String>,
    pub value: Option<String>,
    pub grade: Option<String>,
    pub recommendation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractBoard {
    pub person: Option<String>,
    pub job: Option<String>,
    pub says: Vec<String>,
    pub actions: Vec<String>,
    pub term_rows: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingOfferBoard {
    pub kind: String,
    pub club: Option<String>,
    pub player: Option<String>,
    pub advice: Vec<String>,
    pub actions: Vec<String>,
}

/// Parsed squad management live cards (captains, planner, dynamics, medical).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SquadLiveBoard {
    pub captain: Option<String>,
    pub vice_captain: Option<String>,
    pub captain_candidates: Vec<String>,
    pub planner_season: Option<String>,
    pub planner_positions: Vec<(String, Option<String>)>,
    pub planner_selected_position: Option<String>,
    pub planner_ranked: Vec<String>,
    pub unhappy_summary: Option<String>,
    pub issues: Vec<(String, String)>,
    pub injuries: Vec<(String, String, String)>,
}

/// Parsed club & career boards (standings, vision, board requests, job market).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClubCareerBoard {
    pub competition: Option<String>,
    pub standings: Vec<StandingTable>,
    pub board_grade: Option<String>,
    pub board_mood: Option<String>,
    pub supporters_mood: Option<String>,
    pub objectives: Vec<(String, String)>,
    pub board_requests: Vec<(Option<String>, String)>,
    pub jobs: Vec<JobMarketRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingTable {
    pub group: Option<String>,
    pub rows: Vec<StandingRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingRow {
    pub position: String,
    pub team: String,
    pub played: String,
    pub gd: String,
    pub points: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobMarketRow {
    pub club: String,
    pub competition: Option<String>,
    pub nation: Option<String>,
    pub available: bool,
    pub security: Option<String>,
}

/// Parsed staff & training boards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StaffTrainingBoard {
    pub responsibilities: Vec<ResponsibilityRow>,
    pub individual_training: Vec<IndividualTrainingRow>,
    pub intensity_bands: Vec<TrainingIntensityBandRow>,
    pub mentoring_groups_present: bool,
    pub mentoring_actions: Vec<String>,
    pub mentoring_lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrainingIntensityBandRow {
    pub index: usize,
    pub condition: String,
    pub intensity: String,
    pub enabled: bool,
}

/// Parsed team instructions across in-possession and out-of-possession phases
/// (`game_team_instructions_read`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamInstructionsBoard {
    pub in_possession: Vec<TeamInstructionTile>,
    pub out_of_possession: Vec<TeamInstructionTile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamInstructionTile {
    pub index: usize,
    pub value: String,
    pub editable: bool,
}

/// Parsed opposition instructions (`game_opposition_instructions_read`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OppositionInstructionsBoard {
    pub advisor: Option<String>,
    pub advice: Option<String>,
    pub advice_counter: Option<String>,
    pub players: Vec<OppositionPlayerRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OppositionPlayerRow {
    pub player: String,
    pub position: Option<String>,
    pub rating: Option<String>,
    pub editable: bool,
}

/// Parsed set pieces state (`game_set_piece_routine`, `game_set_piece_priorities`,
/// `game_set_piece_takers_manage`, `game_penalties_manage`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetPiecesBoard {
    pub routine: Option<SetPieceRoutineBoard>,
    pub priorities: Option<SetPiecePrioritiesBoard>,
    pub takers: Option<SetPieceTakersBoard>,
    pub penalty_takers: Vec<RankedTakerRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetPieceRoutineBoard {
    pub set_piece_type: Option<String>,
    pub scenario: Option<String>,
    pub side: Option<String>,
    pub routines: Vec<String>,
    pub current_routine: Option<String>,
    pub note: Option<String>,
    pub slots: Vec<SetPieceRoutineSlotRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetPieceRoutineSlotRow {
    pub slot: String,
    pub area: Option<String>,
    pub category: Option<String>,
    pub instruction: String,
    pub secondary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetPiecePrioritiesBoard {
    pub set_piece_type: Option<String>,
    pub scenario: Option<String>,
    pub category: Option<String>,
    pub categories: Vec<String>,
    pub ranking: Vec<SetPiecePriorityPlayerRow>,
    pub category_order: Vec<SetPieceCategoryOrderRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetPiecePriorityPlayerRow {
    pub rank: usize,
    pub player: String,
    pub number: Option<String>,
    pub status: Option<String>,
    pub ratings: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetPieceCategoryOrderRow {
    pub rank: usize,
    pub category: String,
    pub fixed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetPieceTakersBoard {
    pub set_piece_type: Option<String>,
    pub left_foot: Vec<RankedTakerRow>,
    pub right_foot: Vec<RankedTakerRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedTakerRow {
    pub rank: String,
    pub player: String,
}

/// Parsed transfer centre boards (`game_transfer_activity_read`, `game_transfer_clauses_read`,
/// `game_transfer_history_read`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransfersBoard {
    pub activity: Option<TransferActivityBoard>,
    pub clauses: Option<TransferClausesBoard>,
    pub history: Option<TransferHistoryBoard>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferActivityBoard {
    pub activity_tab: Option<String>,
    pub dof_offers_tab: Option<String>,
    pub transfer_budget: Option<String>,
    pub wage_budget: Option<String>,
    pub potential_transfer_impact: Option<String>,
    pub potential_wage_impact: Option<String>,
    pub current_spending: Option<String>,
    pub empty: bool,
    pub entries: Vec<String>,
    pub selected_player: Option<String>,
    pub offers: Vec<TransferActivityOfferRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferActivityOfferRow {
    pub club: Option<String>,
    pub kind: Option<String>,
    pub terms: Vec<String>,
    pub status: Option<String>,
    pub amount: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferClausesBoard {
    pub tab: Option<String>,
    pub balance: Option<String>,
    pub available_budget: Option<String>,
    pub spent_this_season: Option<String>,
    pub clauses: Vec<TransferClauseRow>,
    pub selected: Option<SelectedClauseDetail>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferClauseRow {
    pub player: String,
    pub clause: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedClauseDetail {
    pub player: Option<String>,
    pub club: Option<String>,
    pub items: Vec<ClauseDetailItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClauseDetailItem {
    pub title: Option<String>,
    pub amount: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferHistoryBoard {
    pub season: Option<String>,
    pub incoming: Vec<TransferHistoryRow>,
    pub outgoing: Vec<TransferHistoryRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferHistoryRow {
    pub date: Option<String>,
    pub player: String,
    pub club: Option<String>,
    pub fee: Option<String>,
}

/// Parsed scouting centre boards (`game_scouting_read`: focuses, assignments, range, priorities).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScoutingBoard {
    pub last_section: Option<String>,
    pub focuses_header: Option<String>,
    pub focuses: Vec<ScoutingFocusRow>,
    pub assignments_summary: Option<String>,
    pub scouts: Vec<ScoutAssignmentRow>,
    pub range_budget: Option<String>,
    pub range_selected: Option<usize>,
    pub range_packages: Vec<ScoutingRangePackageRow>,
    pub priorities_scout: Option<String>,
    pub priorities_empty_lines: Vec<String>,
    pub priorities: Vec<ScoutPriorityRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoutingFocusRow {
    pub index: usize,
    pub name: String,
    pub results: Option<String>,
    pub count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoutAssignmentRow {
    pub name: String,
    pub role: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoutingRangePackageRow {
    pub index: usize,
    pub name: String,
    pub cost: Option<String>,
    pub description: Option<String>,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoutPriorityRow {
    pub rank: Option<String>,
    pub player: String,
    pub grade: Option<String>,
}

/// Shared radar metric card used by both Data Hub and Opposition Report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnalyticsRadarCard {
    pub title: String,
    pub scope: Option<String>,
    pub verdict: Option<String>,
    pub stats: Vec<(String, String)>,
}

/// Parsed Data Hub report (`game_data_hub_read`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataHubBoard {
    pub tab: Option<String>,
    pub tabs: Vec<String>,
    pub summary: Option<String>,
    pub radars: Vec<AnalyticsRadarCard>,
    pub highlights: Vec<DataHubHighlightRow>,
    pub texts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataHubHighlightRow {
    pub title: String,
    pub verdict: String,
    pub comment: Option<String>,
}

/// Parsed next-opponent report (`game_opposition_report_read`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OppositionReportBoard {
    pub tab: Option<String>,
    pub tabs: Vec<String>,
    pub opponent: Option<String>,
    pub standing: Option<String>,
    pub competition: Option<String>,
    pub venue: Option<String>,
    pub date: Option<String>,
    pub time: Option<String>,
    pub manager_name: Option<String>,
    pub manager_details: Vec<(String, String)>,
    pub notable_players: Vec<NotablePlayerRow>,
    pub news: Vec<String>,
    pub summary: Option<String>,
    pub radars: Vec<AnalyticsRadarCard>,
    pub texts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotablePlayerRow {
    pub player: String,
    pub position: Option<String>,
    pub stat: Option<String>,
    pub value: Option<String>,
}

/// One starting player node positioned on a 2D football pitch line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PitchNode {
    pub slot_index: Option<i64>,
    pub slot: String,
    pub name: String,
    pub shirt: Option<u32>,
    pub role: Option<String>,
    pub oop_role: Option<String>,
    pub rating: Option<String>,
    pub flag: Option<String>,
    pub side_order: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResponsibilityRow {
    pub area: String,
    pub responsibility: String,
    pub person: Option<String>,
    pub job: Option<String>,
    pub action: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndividualTrainingRow {
    pub player: String,
    pub ip_role: String,
    pub oop_role: String,
    pub focus: String,
    pub intensity: String,
}

/// All cached interactive domain boards kept in `ManageView`.
#[derive(Clone, Debug, Default)]
pub struct DomainBoards {
    pub inbox_detail: Option<InboxDetailBoard>,
    pub team_sheet: Option<TeamSheetBoard>,
    pub match_live: MatchLiveBoard,
    pub tactics: TacticsBoard,
    pub team_instructions: TeamInstructionsBoard,
    pub opposition_instructions: Option<OppositionInstructionsBoard>,
    pub set_pieces: SetPiecesBoard,
    pub data_hub: Option<DataHubBoard>,
    pub opposition_report: Option<OppositionReportBoard>,
    pub recruitment: RecruitmentBoard,
    pub scouting: ScoutingBoard,
    pub transfers: TransfersBoard,
    pub squad: SquadLiveBoard,
    pub club_career: ClubCareerBoard,
    pub staff_training: StaffTrainingBoard,
}

impl DomainBoards {
    /// Update the matching interactive board from any successful engine call.
    pub fn ingest(&mut self, action_name: &str, value: &Value) {
        match action_name {
            "game_inbox_view" => self.inbox_detail = parse_inbox_detail(value),
            "game_team_sheet" => self.team_sheet = parse_team_sheet(value),
            "game_match_stats_read" => parse_match_stats(value, &mut self.match_live),
            "game_team_talk" => parse_team_talk(value, &mut self.match_live),
            "game_match_shout" => parse_match_shout(value, &mut self.match_live),
            "game_press_conference" => parse_press_conference(value, &mut self.match_live),
            "game_tactic_effectiveness_read" => {
                parse_tactic_effectiveness(value, &mut self.tactics)
            }
            "game_roles_read" => parse_roles(value, &mut self.tactics),
            "game_team_instructions_read" => {
                parse_team_instructions(value, &mut self.team_instructions)
            }
            "game_opposition_instructions_read" => {
                self.opposition_instructions = parse_opposition_instructions(value);
            }
            "game_set_piece_routine" => {
                self.set_pieces.routine = parse_set_piece_routine(value);
            }
            "game_set_piece_priorities" => {
                if let Some(parsed) = parse_set_piece_priorities(value) {
                    self.set_pieces.priorities = Some(parsed);
                }
            }
            "game_set_piece_takers_manage" => {
                if let Some(parsed) = parse_set_piece_takers(value) {
                    self.set_pieces.takers = Some(parsed);
                }
            }
            "game_penalties_manage" => parse_penalty_takers(value, &mut self.set_pieces),
            "game_data_hub_read" => self.data_hub = parse_data_hub(value),
            "game_opposition_report_read" => {
                self.opposition_report = parse_opposition_report(value);
            }
            "game_recruitment_read" => parse_scout_reports(value, &mut self.recruitment),
            "game_shortlist_read" => parse_shortlist(value, &mut self.recruitment),
            "game_scouting_read" => parse_scouting(value, &mut self.scouting),
            "game_transfer_activity_read" => {
                self.transfers.activity = parse_transfer_activity(value);
            }
            "game_transfer_clauses_read" => {
                self.transfers.clauses = parse_transfer_clauses(value);
            }
            "game_transfer_history_read" => {
                self.transfers.history = parse_transfer_history(value);
            }
            "game_contract_negotiate" => {
                self.recruitment.contract = parse_contract(value);
            }
            "game_trade_offer" => {
                self.recruitment.incoming_offer = parse_incoming_offer(value);
            }
            "game_captains_manage" => parse_captains(value, &mut self.squad),
            "game_squad_planner_read" => parse_squad_planner(value, &mut self.squad),
            "game_squad_dynamics_read" => parse_dynamics(value, &mut self.squad),
            "game_medical_read" => parse_medical(value, &mut self.squad),
            "game_standings_read" => parse_standings(value, &mut self.club_career),
            "game_club_vision_read" => parse_club_vision(value, &mut self.club_career),
            "game_board_request_make" => parse_board_requests(value, &mut self.club_career),
            "game_job_market_read" => parse_job_market(value, &mut self.club_career),
            "game_staff_responsibilities_read" => {
                parse_responsibilities(value, &mut self.staff_training)
            }
            "game_individual_training_read" => {
                parse_individual_training(value, &mut self.staff_training)
            }
            "game_training_intensity_read" => {
                parse_training_intensity(value, &mut self.staff_training)
            }
            "game_mentoring_manage" => parse_mentoring(value, &mut self.staff_training),
            _ => {}
        }
    }
}

fn s(val: &Value, key: &str) -> Option<String> {
    val.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn score_range_text(val: Option<&Value>) -> Option<String> {
    let obj = val?.as_object()?;
    if let Some(exact) = obj.get("value").and_then(Value::as_i64) {
        return Some(exact.to_string());
    }
    let min = obj.get("min").and_then(Value::as_i64)?;
    let max = obj.get("max").and_then(Value::as_i64)?;
    Some(if min == max {
        min.to_string()
    } else {
        format!("{min}–{max}")
    })
}

fn star_range_text(val: Option<&Value>) -> Option<String> {
    let obj = val?.as_object()?;
    let min = obj.get("stars_min").and_then(Value::as_f64)?;
    let max = obj.get("stars_max").and_then(Value::as_f64)?;
    if (min - max).abs() < 0.01 {
        Some(format!("{min:.1}★"))
    } else {
        Some(format!("{min:.1}–{max:.1}★"))
    }
}

pub fn parse_inbox_detail(value: &Value) -> Option<InboxDetailBoard> {
    let msg = value.get("message")?;
    let index = msg.get("index").and_then(Value::as_i64)?;
    let title = s(msg, "title").unwrap_or_else(|| format!("Message #{index}"));
    let sender = s(value, "sender");
    let body = s(value, "body");
    let actions = value
        .get("actions")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut advice_items = Vec::new();
    if let Some(cards) = value.get("advice").and_then(Value::as_array) {
        for card in cards {
            let topic = s(card, "topic");
            if let Some(items) = card.get("items").and_then(Value::as_array) {
                for item in items {
                    let Some(idx) = item.get("index").and_then(Value::as_u64) else {
                        continue;
                    };
                    advice_items.push(AdviceItemRow {
                        index: idx as usize,
                        topic: topic.clone(),
                        group: s(item, "group").unwrap_or_default(),
                        subject: s(item, "subject").unwrap_or_else(|| String::from("Item")),
                        advice: s(item, "advice"),
                        action: s(item, "action"),
                        done: s(item, "done"),
                    });
                }
            }
        }
    }
    Some(InboxDetailBoard {
        index,
        title,
        sender,
        body,
        actions,
        advice_items,
    })
}

fn parse_sheet_rows(value: &Value, key: &str) -> Vec<SheetPlayerRow> {
    let Some(items) = value.get(key).and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|row| SheetPlayerRow {
            selection_index: row.get("selection_index").and_then(Value::as_i64),
            slot: s(row, "slot"),
            roles: row
                .get("roles")
                .and_then(Value::as_array)
                .map(|r| {
                    r.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            shirt: row.get("shirt").and_then(Value::as_u64).map(|n| n as u32),
            name: s(row, "name").unwrap_or_else(|| String::from("Unknown")),
            positions: s(row, "positions"),
            flag: s(row, "flag"),
            rating: s(row, "rating"),
        })
        .collect()
}

pub fn parse_team_sheet(value: &Value) -> Option<TeamSheetBoard> {
    if value.get("pitch").is_none() && value.get("bench").is_none() {
        return None;
    }
    Some(TeamSheetBoard {
        complete: value
            .get("complete")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        pitch: parse_sheet_rows(value, "pitch"),
        bench: parse_sheet_rows(value, "bench"),
        left_out: parse_sheet_rows(value, "left_out"),
    })
}

fn parse_match_stats(value: &Value, board: &mut MatchLiveBoard) {
    board.clock = s(value, "clock");
    board.home_team = s(value, "home_team");
    board.away_team = s(value, "away_team");
    board.score = s(value, "score");
    board.mentality = s(value, "mentality");
    board.dugout_advice = s(value, "dugout_advice");
    if let Some(xg) = value.get("xg") {
        board.xg_home = s(xg, "home");
        board.xg_away = s(xg, "away");
    }
}

fn parse_team_talk(value: &Value, board: &mut MatchLiveBoard) {
    let Some(statements) = value
        .get("team_talk")
        .and_then(|tt| tt.get("statements"))
        .and_then(Value::as_array)
    else {
        return;
    };
    board.team_talk_statements = statements
        .iter()
        .filter_map(|item| {
            Some(TalkStatementRow {
                index: item.get("index").and_then(Value::as_u64)? as usize,
                text: s(item, "text")?,
                recommended: item
                    .get("assistant_recommended")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect();
}

fn parse_match_shout(value: &Value, board: &mut MatchLiveBoard) {
    if let Some(items) = value.get("available").and_then(Value::as_array) {
        board.shouts = items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
}

fn parse_press_conference(value: &Value, board: &mut MatchLiveBoard) {
    board.press_question = s(value, "question");
    board.press_choices = value
        .get("choices")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|c| {
                    Some(PressChoiceRow {
                        index: c.get("index").and_then(Value::as_u64)? as usize,
                        text: s(c, "text")?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
}

fn parse_tactic_effectiveness(value: &Value, board: &mut TacticsBoard) {
    if let Some(slots) = value.get("tactic_slots").and_then(Value::as_array) {
        board.tactic_slots = slots
            .iter()
            .filter_map(|item| {
                Some(TacticSlotSummary {
                    slot: item.get("tactic_slot").and_then(Value::as_u64)?,
                    name: s(item, "name"),
                    active: item.get("active").and_then(Value::as_bool).unwrap_or(false),
                })
            })
            .collect();
    }
    if let Some(eff) = value.get("effectiveness") {
        board.overall = score_range_text(eff.get("overall"));
        board.understanding =
            score_range_text(eff.get("understanding").and_then(|u| u.get("overall")));
        board.player_ability =
            score_range_text(eff.get("player_ability").and_then(|u| u.get("overall")));
        board.buy_in = score_range_text(eff.get("player_buy_in").and_then(|u| u.get("overall")));
        board.next_match = score_range_text(eff.get("next_match").and_then(|u| u.get("overall")));
        board.warnings = eff
            .get("warnings")
            .and_then(Value::as_array)
            .map(|w| {
                w.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
    }
    if let Some(slots) = value.get("slots").and_then(Value::as_array) {
        board.slots = slots
            .iter()
            .enumerate()
            .map(|(fallback, item)| {
                let ip = item
                    .get("in_possession_roles")
                    .and_then(Value::as_array)
                    .and_then(|r| {
                        r.iter()
                            .find(|x| x.get("selected").and_then(Value::as_bool) == Some(true))
                            .and_then(|x| s(x, "role_name"))
                    });
                let oop = item
                    .get("out_of_possession_roles")
                    .and_then(Value::as_array)
                    .and_then(|r| {
                        r.iter()
                            .find(|x| x.get("selected").and_then(Value::as_bool) == Some(true))
                            .and_then(|x| s(x, "role_name"))
                    });
                TacticPlayerSlotRow {
                    slot: item
                        .get("slot")
                        .and_then(Value::as_i64)
                        .unwrap_or(fallback as i64),
                    position: s(item, "position"),
                    player: s(item, "player"),
                    ip_role: ip,
                    oop_role: oop,
                    stars: star_range_text(item.get("current_role_fit")),
                }
            })
            .collect();
    }
}

fn parse_roles(value: &Value, board: &mut TacticsBoard) {
    let Some(slots) = value.get("slots").and_then(Value::as_array) else {
        return;
    };
    board.slots = slots
        .iter()
        .enumerate()
        .map(|(fallback, item)| TacticPlayerSlotRow {
            slot: item
                .get("slot")
                .and_then(Value::as_i64)
                .unwrap_or(fallback as i64),
            position: None,
            player: s(item, "person"),
            ip_role: item.get("in_possession").and_then(|p| s(p, "role")),
            oop_role: item.get("out_of_possession").and_then(|p| s(p, "role")),
            stars: None,
        })
        .collect();
}

fn parse_scout_reports(value: &Value, board: &mut RecruitmentBoard) {
    let Some(items) = value.get("scout_reports").and_then(Value::as_array) else {
        return;
    };
    board.list_kind = "Scout Reports";
    board.players = items
        .iter()
        .map(|r| ScoutPlayerRow {
            name: s(r, "name").unwrap_or_else(|| String::from("Unknown")),
            age: r.get("age").and_then(Value::as_u64).map(|n| n as u32),
            club: s(r, "club"),
            position: s(r, "positions"),
            value: s(r, "value"),
            grade: r
                .get("grade")
                .and_then(Value::as_u64)
                .map(|g| g.to_string()),
            recommendation: s(r, "recommendation"),
        })
        .collect();
}

fn parse_shortlist(value: &Value, board: &mut RecruitmentBoard) {
    let Some(items) = value.get("players").and_then(Value::as_array) else {
        return;
    };
    board.list_kind = "Live Shortlist";
    board.players = items
        .iter()
        .map(|r| ScoutPlayerRow {
            name: s(r, "name").unwrap_or_else(|| String::from("Unknown")),
            age: r.get("age").and_then(Value::as_u64).map(|n| n as u32),
            club: s(r, "club"),
            position: s(r, "position"),
            value: s(r, "estimated_value"),
            grade: s(r, "recommendation_grade"),
            recommendation: s(r, "recommendation"),
        })
        .collect();
}

fn parse_contract(value: &Value) -> Option<ContractBoard> {
    if value.get("person").is_none() && value.get("term_rows").is_none() {
        return None;
    }
    let says = value
        .get("says")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let actions = value
        .get("actions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let term_rows = value
        .get("term_rows")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let term = s(row, "term")?;
                    let val = s(row, "value").unwrap_or_else(|| String::from("—"));
                    Some((term, val))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(ContractBoard {
        person: s(value, "person"),
        job: s(value, "job"),
        says,
        actions,
        term_rows,
    })
}

fn parse_incoming_offer(value: &Value) -> Option<IncomingOfferBoard> {
    let source = value.get("offer").unwrap_or(value);
    let kind = s(source, "kind")?;
    let advice = source
        .get("advice")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let actions = source
        .get("actions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Some(IncomingOfferBoard {
        kind,
        club: s(source, "club"),
        player: s(source, "player"),
        advice,
        actions,
    })
}

fn parse_captains(value: &Value, board: &mut SquadLiveBoard) {
    if value.get("dry_run").and_then(Value::as_bool) == Some(true) {
        return;
    }
    if value.get("captain").is_some() || value.get("vice_captain").is_some() {
        board.captain = s(value, "captain");
        board.vice_captain = s(value, "vice_captain");
    }
    if let Some(candidates) = value.get("candidates").and_then(Value::as_array) {
        board.captain_candidates = candidates.iter().filter_map(|c| s(c, "player")).collect();
    }
}

fn parse_squad_planner(value: &Value, board: &mut SquadLiveBoard) {
    board.planner_season = s(value, "season");
    board.planner_selected_position = s(value, "selected_position");
    if let Some(positions) = value.get("positions").and_then(Value::as_array) {
        board.planner_positions = positions
            .iter()
            .filter_map(|p| Some((s(p, "position")?, s(p, "ability"))))
            .collect();
    }
    board.planner_ranked = value
        .get("ranked_players")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
}

fn parse_dynamics(value: &Value, board: &mut SquadLiveBoard) {
    board.unhappy_summary = s(value, "unhappy_summary");
    if let Some(issues) = value.get("issues").and_then(Value::as_array) {
        board.issues = issues
            .iter()
            .filter_map(|item| {
                let player = s(item, "player")?;
                let reason = s(item, "reason").unwrap_or_else(|| String::from("Issue"));
                Some((player, reason))
            })
            .collect();
    }
}

fn parse_medical(value: &Value, board: &mut SquadLiveBoard) {
    if let Some(injuries) = value.get("injuries").and_then(Value::as_array) {
        board.injuries = injuries
            .iter()
            .filter_map(|item| {
                let player = s(item, "player")?;
                let injury = s(item, "injury").unwrap_or_else(|| String::from("Injured"));
                let returns = s(item, "returns_in")
                    .or_else(|| s(item, "duration"))
                    .unwrap_or_else(|| String::from("—"));
                Some((player, injury, returns))
            })
            .collect();
    }
}

fn parse_standings(value: &Value, board: &mut ClubCareerBoard) {
    board.competition = s(value, "competition");
    let Some(tables) = value.get("tables").and_then(Value::as_array) else {
        return;
    };
    board.standings = tables
        .iter()
        .map(|tbl| {
            let group = s(tbl, "group");
            let rows = tbl
                .get("rows")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .map(|r| StandingRow {
                            position: s(r, "position").unwrap_or_else(|| String::from("—")),
                            team: s(r, "team").unwrap_or_else(|| String::from("—")),
                            played: s(r, "played").unwrap_or_else(|| String::from("—")),
                            gd: s(r, "goal_difference").unwrap_or_else(|| String::from("—")),
                            points: s(r, "points").unwrap_or_else(|| String::from("—")),
                        })
                        .collect()
                })
                .unwrap_or_default();
            StandingTable { group, rows }
        })
        .collect();
}

fn parse_club_vision(value: &Value, board: &mut ClubCareerBoard) {
    board.board_grade = s(value, "board_grade");
    board.board_mood = s(value, "board_mood");
    board.supporters_mood = s(value, "supporters_mood");
    if let Some(objectives) = value.get("objectives").and_then(Value::as_array) {
        board.objectives = objectives
            .iter()
            .filter_map(|o| {
                let text = s(o, "objective")?;
                let status = s(o, "progress")
                    .or_else(|| s(o, "importance"))
                    .unwrap_or_else(|| String::from("—"));
                Some((text, status))
            })
            .collect();
    }
}

fn parse_board_requests(value: &Value, board: &mut ClubCareerBoard) {
    if let Some(items) = value.get("requests").and_then(Value::as_array) {
        board.board_requests = items
            .iter()
            .filter_map(|item| Some((s(item, "category"), s(item, "request")?)))
            .collect();
    }
}

fn parse_job_market(value: &Value, board: &mut ClubCareerBoard) {
    let Some(items) = value.get("jobs").and_then(Value::as_array) else {
        return;
    };
    board.jobs = items
        .iter()
        .filter_map(|j| {
            Some(JobMarketRow {
                club: s(j, "club")?,
                competition: s(j, "competition"),
                nation: s(j, "nation"),
                available: j.get("available").and_then(Value::as_bool).unwrap_or(false),
                security: s(j, "security"),
            })
        })
        .collect();
}

fn parse_responsibilities(value: &Value, board: &mut StaffTrainingBoard) {
    let Some(items) = value.get("responsibilities").and_then(Value::as_array) else {
        return;
    };
    board.responsibilities = items
        .iter()
        .filter_map(|r| {
            Some(ResponsibilityRow {
                area: s(r, "area").unwrap_or_else(|| String::from("staff")),
                responsibility: s(r, "responsibility")?,
                person: s(r, "person"),
                job: s(r, "job"),
                action: s(r, "action"),
            })
        })
        .collect();
}

fn parse_individual_training(value: &Value, board: &mut StaffTrainingBoard) {
    let Some(items) = value.get("players").and_then(Value::as_array) else {
        return;
    };
    board.individual_training = items
        .iter()
        .filter_map(|p| {
            Some(IndividualTrainingRow {
                player: s(p, "player")?,
                ip_role: s(p, "in_possession_role").unwrap_or_else(|| String::from("—")),
                oop_role: s(p, "out_of_possession_role").unwrap_or_else(|| String::from("—")),
                focus: s(p, "additional_focus").unwrap_or_else(|| String::from("—")),
                intensity: s(p, "intensity").unwrap_or_else(|| String::from("—")),
            })
        })
        .collect();
}

fn parse_mentoring(value: &Value, board: &mut StaffTrainingBoard) {
    if let Some(has) = value.get("has_groups").and_then(Value::as_bool) {
        board.mentoring_groups_present = has;
    }
    if let Some(actions) = value.get("actions").and_then(Value::as_array) {
        board.mentoring_actions = actions
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
    if let Some(texts) = value.get("texts").and_then(Value::as_array) {
        board.mentoring_lines = texts
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
}

fn parse_training_intensity(value: &Value, board: &mut StaffTrainingBoard) {
    let Some(items) = value.get("bands").and_then(Value::as_array) else {
        return;
    };
    board.intensity_bands = items
        .iter()
        .enumerate()
        .filter_map(|(fallback, item)| {
            let condition = s(item, "condition")?;
            let index = item
                .get("index")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(fallback);
            let intensity = s(item, "intensity").unwrap_or_else(|| String::from("—"));
            let enabled = item.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            Some(TrainingIntensityBandRow {
                index,
                condition,
                intensity,
                enabled,
            })
        })
        .collect();
}

fn parse_instruction_tiles(items: &[Value]) -> Vec<TeamInstructionTile> {
    items
        .iter()
        .enumerate()
        .filter_map(|(fallback, item)| {
            let value = s(item, "value")?;
            let index = item
                .get("index")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(fallback);
            let editable = item
                .get("editable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(TeamInstructionTile {
                index,
                value,
                editable,
            })
        })
        .collect()
}

fn parse_team_instructions(value: &Value, board: &mut TeamInstructionsBoard) {
    if let Some(ip) = value.get("in_possession").and_then(Value::as_array) {
        board.in_possession = parse_instruction_tiles(ip);
    }
    if let Some(oop) = value.get("out_of_possession").and_then(Value::as_array) {
        board.out_of_possession = parse_instruction_tiles(oop);
    }
}

pub fn parse_opposition_instructions(value: &Value) -> Option<OppositionInstructionsBoard> {
    let players_arr = value.get("players").and_then(Value::as_array)?;
    let players = players_arr
        .iter()
        .filter_map(|item| {
            let player = s(item, "player")?;
            Some(OppositionPlayerRow {
                player,
                position: s(item, "position"),
                rating: s(item, "rating"),
                editable: item
                    .get("editable")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect();
    Some(OppositionInstructionsBoard {
        advisor: s(value, "advisor"),
        advice: s(value, "advice"),
        advice_counter: s(value, "advice_counter"),
        players,
    })
}

fn string_or_int(val: Option<&Value>) -> Option<String> {
    let val = val?;
    match val {
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Value::Number(num) => Some(num.to_string()),
        _ => None,
    }
}

fn string_vec(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| string_or_int(Some(item)))
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_set_piece_routine(value: &Value) -> Option<SetPieceRoutineBoard> {
    if value.get("slots").is_none() && value.get("routines").is_none() {
        return None;
    }
    let preview = value.get("preview");
    let set_piece_type = preview
        .and_then(|p| s(p, "set_piece_type"))
        .or_else(|| s(value, "set_piece_type"));
    let scenario = preview
        .and_then(|p| s(p, "scenario"))
        .or_else(|| s(value, "scenario"));
    let slots = value
        .get("slots")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let slot = s(item, "slot")?;
                    Some(SetPieceRoutineSlotRow {
                        slot,
                        area: s(item, "area"),
                        category: s(item, "category"),
                        instruction: s(item, "instruction").unwrap_or_else(|| String::from("—")),
                        secondary: s(item, "secondary"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(SetPieceRoutineBoard {
        set_piece_type,
        scenario,
        side: s(value, "side"),
        routines: string_vec(value, "routines"),
        current_routine: string_or_int(value.get("current_routine")),
        note: s(value, "note"),
        slots,
    })
}

pub fn parse_set_piece_priorities(value: &Value) -> Option<SetPiecePrioritiesBoard> {
    let lists = value.get("after").or_else(|| value.get("lists"))?;
    let ranking = lists
        .get("ranking")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .enumerate()
                .filter_map(|(fallback, item)| {
                    let player = s(item, "player")?;
                    let rank = item
                        .get("rank")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize)
                        .unwrap_or(fallback + 1);
                    let ratings = item
                        .get("ratings")
                        .and_then(Value::as_object)
                        .map(|map| {
                            map.iter()
                                .filter_map(|(k, v)| Some((k.clone(), string_or_int(Some(v))?)))
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(SetPiecePriorityPlayerRow {
                        rank,
                        player,
                        number: string_or_int(item.get("number")),
                        status: s(item, "status"),
                        ratings,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let category_order = lists
        .get("category_order")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .enumerate()
                .filter_map(|(fallback, item)| {
                    let category = s(item, "category")?;
                    let rank = item
                        .get("rank")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize)
                        .unwrap_or(fallback + 1);
                    let fixed = item.get("fixed").and_then(Value::as_bool).unwrap_or(false);
                    Some(SetPieceCategoryOrderRow {
                        rank,
                        category,
                        fixed,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(SetPiecePrioritiesBoard {
        set_piece_type: s(value, "set_piece_type"),
        scenario: s(value, "scenario"),
        category: s(lists, "category"),
        categories: string_vec(lists, "categories"),
        ranking,
        category_order,
    })
}

fn parse_ranked_takers(value: &Value, key: &str) -> Vec<RankedTakerRow> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .enumerate()
                .filter_map(|(fallback, item)| {
                    let player = s(item, "player")?;
                    let rank = string_or_int(item.get("rank"))
                        .unwrap_or_else(|| (fallback + 1).to_string());
                    Some(RankedTakerRow { rank, player })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_set_piece_takers(value: &Value) -> Option<SetPieceTakersBoard> {
    if value.get("left_foot").is_none() && value.get("right_foot").is_none() {
        return None;
    }
    Some(SetPieceTakersBoard {
        set_piece_type: s(value, "set_piece_type"),
        left_foot: parse_ranked_takers(value, "left_foot"),
        right_foot: parse_ranked_takers(value, "right_foot"),
    })
}

fn parse_penalty_takers(value: &Value, board: &mut SetPiecesBoard) {
    if value.get("takers").is_some() {
        board.penalty_takers = parse_ranked_takers(value, "takers");
    }
}

pub fn parse_transfer_activity(value: &Value) -> Option<TransferActivityBoard> {
    if value.get("entries").is_none()
        && value.get("offers").is_none()
        && value.get("transfer_budget").is_none()
    {
        return None;
    }
    let offers = value
        .get("offers")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| TransferActivityOfferRow {
                    club: s(item, "club"),
                    kind: s(item, "kind"),
                    terms: string_vec(item, "terms"),
                    status: s(item, "status"),
                    amount: s(item, "amount"),
                })
                .collect()
        })
        .unwrap_or_default();
    let entries = string_vec(value, "entries");
    let empty = value
        .get("empty")
        .and_then(Value::as_bool)
        .unwrap_or(entries.is_empty());
    Some(TransferActivityBoard {
        activity_tab: s(value, "activity_tab"),
        dof_offers_tab: s(value, "dof_offers_tab"),
        transfer_budget: s(value, "transfer_budget"),
        wage_budget: s(value, "wage_budget"),
        potential_transfer_impact: s(value, "potential_transfer_impact"),
        potential_wage_impact: s(value, "potential_wage_impact"),
        current_spending: s(value, "current_spending"),
        empty,
        entries,
        selected_player: s(value, "selected_player"),
        offers,
    })
}

pub fn parse_transfer_clauses(value: &Value) -> Option<TransferClausesBoard> {
    let clause_rows = value.get("clauses").and_then(Value::as_array)?;
    let clauses = clause_rows
        .iter()
        .filter_map(|item| {
            let player = s(item, "player")?;
            Some(TransferClauseRow {
                player,
                clause: s(item, "clause"),
            })
        })
        .collect();
    let selected = value.get("selected").and_then(|sel| {
        let obj = sel.as_object()?;
        let items = obj
            .get("items")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|it| ClauseDetailItem {
                        title: s(it, "title"),
                        amount: s(it, "amount"),
                        description: s(it, "description"),
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let player = s(sel, "player");
        let club = s(sel, "club");
        if player.is_none() && club.is_none() && items.is_empty() {
            return None;
        }
        Some(SelectedClauseDetail {
            player,
            club,
            items,
        })
    });
    Some(TransferClausesBoard {
        tab: s(value, "tab"),
        balance: s(value, "balance"),
        available_budget: s(value, "available_budget"),
        spent_this_season: s(value, "spent_this_season"),
        clauses,
        selected,
    })
}

fn parse_transfer_history_rows(value: &Value, key: &str) -> Vec<TransferHistoryRow> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let player = s(item, "player")?;
                    Some(TransferHistoryRow {
                        date: s(item, "date"),
                        player,
                        club: s(item, "club"),
                        fee: s(item, "fee"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_transfer_history(value: &Value) -> Option<TransferHistoryBoard> {
    if value.get("in").is_none() && value.get("out").is_none() {
        return None;
    }
    Some(TransferHistoryBoard {
        season: s(value, "season"),
        incoming: parse_transfer_history_rows(value, "in"),
        outgoing: parse_transfer_history_rows(value, "out"),
    })
}

fn parse_scouting(value: &Value, board: &mut ScoutingBoard) {
    let Some(section) = s(value, "section") else {
        return;
    };
    board.last_section = Some(section.clone());
    match section.as_str() {
        "focuses" => {
            board.focuses_header = s(value, "header");
            if let Some(items) = value.get("focuses").and_then(Value::as_array) {
                board.focuses = items
                    .iter()
                    .enumerate()
                    .filter_map(|(index, item)| {
                        let name = s(item, "name")?;
                        Some(ScoutingFocusRow {
                            index,
                            name,
                            results: s(item, "results"),
                            count: item.get("count").and_then(Value::as_u64).map(|n| n as u32),
                        })
                    })
                    .collect();
            }
        }
        "assignments" => {
            board.assignments_summary = s(value, "summary");
            if let Some(items) = value.get("scouts").and_then(Value::as_array) {
                board.scouts = items
                    .iter()
                    .filter_map(|item| {
                        let name = s(item, "name")?;
                        Some(ScoutAssignmentRow {
                            name,
                            role: s(item, "role"),
                        })
                    })
                    .collect();
            }
        }
        "range" => {
            board.range_budget = s(value, "budget_remaining");
            board.range_selected = value
                .get("selected")
                .and_then(Value::as_u64)
                .map(|n| n as usize);
            if let Some(items) = value.get("packages").and_then(Value::as_array) {
                board.range_packages = items
                    .iter()
                    .enumerate()
                    .filter_map(|(fallback, item)| {
                        let name = s(item, "name")?;
                        let index = item
                            .get("index")
                            .and_then(Value::as_u64)
                            .map(|n| n as usize)
                            .unwrap_or(fallback);
                        let selected = item
                            .get("selected")
                            .and_then(Value::as_bool)
                            .unwrap_or(board.range_selected == Some(index));
                        Some(ScoutingRangePackageRow {
                            index,
                            name,
                            cost: s(item, "cost"),
                            description: s(item, "description"),
                            selected,
                        })
                    })
                    .collect();
            }
        }
        "priorities" => {
            board.priorities_scout = s(value, "scout");
            board.priorities_empty_lines = string_vec(value, "lines");
            if let Some(items) = value.get("players").and_then(Value::as_array) {
                board.priorities = items
                    .iter()
                    .filter_map(|item| {
                        let player = s(item, "player")?;
                        Some(ScoutPriorityRow {
                            rank: string_or_int(item.get("rank")),
                            player,
                            grade: s(item, "grade"),
                        })
                    })
                    .collect();
            }
        }
        _ => {}
    }
}

fn parse_radars(value: &Value) -> Vec<AnalyticsRadarCard> {
    value
        .get("radars")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let title = s(item, "title")?;
                    let stats = item
                        .get("stats")
                        .and_then(Value::as_object)
                        .map(|map| {
                            map.iter()
                                .filter_map(|(k, v)| Some((k.clone(), string_or_int(Some(v))?)))
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(AnalyticsRadarCard {
                        title,
                        scope: s(item, "scope"),
                        verdict: s(item, "verdict"),
                        stats,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_data_hub(value: &Value) -> Option<DataHubBoard> {
    if value.get("tab").is_none()
        && value.get("radars").is_none()
        && value.get("highlights").is_none()
        && value.get("texts").is_none()
    {
        return None;
    }
    let highlights = value
        .get("highlights")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let title = s(item, "title")?;
                    let verdict = s(item, "verdict").unwrap_or_else(|| String::from("—"));
                    Some(DataHubHighlightRow {
                        title,
                        verdict,
                        comment: s(item, "comment"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(DataHubBoard {
        tab: s(value, "tab"),
        tabs: string_vec(value, "tabs"),
        summary: s(value, "summary"),
        radars: parse_radars(value),
        highlights,
        texts: string_vec(value, "texts"),
    })
}

pub fn parse_opposition_report(value: &Value) -> Option<OppositionReportBoard> {
    if value.get("tab").is_none()
        && value.get("next_match").is_none()
        && value.get("manager").is_none()
        && value.get("texts").is_none()
    {
        return None;
    }
    let next_match = value.get("next_match");
    let manager = value.get("manager").and_then(Value::as_object);
    let manager_name =
        manager.and_then(|m| m.get("name").and_then(Value::as_str).map(str::to_owned));
    let manager_details = manager
        .map(|m| {
            m.iter()
                .filter(|(k, _)| k.as_str() != "name")
                .filter_map(|(k, v)| Some((k.clone(), string_or_int(Some(v))?)))
                .collect()
        })
        .unwrap_or_default();
    let notable_players = value
        .get("notable_players")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let player = s(item, "player")?;
                    Some(NotablePlayerRow {
                        player,
                        position: s(item, "position"),
                        stat: s(item, "stat"),
                        value: s(item, "value"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(OppositionReportBoard {
        tab: s(value, "tab"),
        tabs: string_vec(value, "tabs"),
        opponent: next_match.and_then(|m| s(m, "opponent")),
        standing: next_match.and_then(|m| s(m, "standing")),
        competition: next_match.and_then(|m| s(m, "competition")),
        venue: next_match.and_then(|m| s(m, "venue")),
        date: next_match.and_then(|m| s(m, "date")),
        time: next_match.and_then(|m| s(m, "time")),
        manager_name,
        manager_details,
        notable_players,
        news: string_vec(value, "news"),
        summary: s(value, "summary"),
        radars: parse_radars(value),
        texts: string_vec(value, "texts"),
    })
}

/// Group the 11 starting players of a [`TeamSheetBoard`] into 5 football pitch lines:
/// `0: GK`, `1: DEF`, `2: DM/WB`, `3: MID/W`, `4: AM/FWD`.
///
/// Recognises Portuguese and English FM slot codes (`GR`/`GK`, `D (C)`/`DC`, `MD`/`DM`, `DA`/`WB`,
/// `M (C)`/`MC`, `MO`/`AM`, `PL`/`ST`, etc.) and sorts each line left-to-right. Numeric or
/// unrecognised slot labels fall back cleanly to a 1-4-3-3 layout.
pub fn pitch_lines(sheet: &TeamSheetBoard) -> Vec<Vec<PitchNode>> {
    let mut lines: Vec<Vec<PitchNode>> = vec![Vec::new(); 5];
    for (idx, row) in sheet.pitch.iter().take(11).enumerate() {
        let raw_slot = row.slot.as_deref().unwrap_or("");
        let (line, side_order) = classify_pitch_slot(raw_slot, idx);
        let slot_label = row
            .slot
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("#{}", idx + 1));
        lines[line].push(PitchNode {
            slot_index: row.selection_index.or(Some(idx as i64)),
            slot: slot_label,
            name: row.name.clone(),
            shirt: row.shirt,
            role: row.roles.first().cloned(),
            oop_role: row.roles.get(1).cloned(),
            rating: row.rating.clone(),
            flag: row.flag.clone(),
            side_order,
        });
    }
    for line in &mut lines {
        line.sort_by_key(|node| node.side_order);
    }
    lines
}

/// Group the 11 starting slots of a [`TacticsBoard`] into 5 football pitch lines:
/// `0: GK`, `1: DEF`, `2: DM/WB`, `3: MID/W`, `4: AM/FWD`.
///
/// Uses each slot's `position` string when present (e.g. from `game_tactic_effectiveness_read`),
/// falling back cleanly to a 1-4-3-3 layout when slot names are numeric or absent (e.g. from
/// `game_roles_read`).
pub fn pitch_lines_from_tactics(tactics: &TacticsBoard) -> Vec<Vec<PitchNode>> {
    let mut lines: Vec<Vec<PitchNode>> = vec![Vec::new(); 5];
    for (idx, row) in tactics.slots.iter().take(11).enumerate() {
        let raw_slot = row.position.as_deref().unwrap_or("");
        let (line, side_order) = classify_pitch_slot(raw_slot, idx);
        let slot_label = row
            .position
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("#{}", row.slot + 1));
        lines[line].push(PitchNode {
            slot_index: Some(row.slot),
            slot: slot_label,
            name: row.player.clone().unwrap_or_else(|| String::from("Empty")),
            shirt: None,
            role: row.ip_role.clone(),
            oop_role: row.oop_role.clone(),
            rating: row.stars.clone(),
            flag: None,
            side_order,
        });
    }
    for line in &mut lines {
        line.sort_by_key(|node| node.side_order);
    }
    lines
}

fn fallback_1_4_3_3(idx: usize) -> (usize, u8) {
    match idx {
        0 => (0, 2),
        1 => (1, 0),
        2 => (1, 1),
        3 => (1, 3),
        4 => (1, 4),
        5 => (3, 0),
        6 => (3, 2),
        7 => (3, 4),
        8 => (4, 0),
        9 => (4, 2),
        _ => (4, 4),
    }
}

/// Classify a slot string into `(line_index 0..=4, side_order 0..=4)` with 1-4-3-3 fallback.
fn classify_pitch_slot(raw: &str, idx: usize) -> (usize, u8) {
    let primary = raw.split(',').next().unwrap_or("").trim();
    if primary.is_empty()
        || primary
            .trim_start_matches('#')
            .chars()
            .all(|c| c.is_ascii_digit())
    {
        return fallback_1_4_3_3(idx);
    }

    let upper = primary.to_uppercase();
    let (base_part, paren_side) = match upper.split_once('(') {
        Some((before, after)) => (before.trim(), after.trim_end_matches(')').trim()),
        None => (upper.as_str(), ""),
    };
    let base = base_part.split('/').next().unwrap_or(base_part).trim();

    let line = match base {
        // Line 0: Goalkeeper
        "GK" | "GR" | "G" | "POR" | "TW" | "GB" => Some(0),
        // Line 1: Defenders
        "D" | "DL" | "DC" | "DR" | "DE" | "DD" | "DCL" | "DCR" | "DLC" | "DRC" | "CB" | "LCB"
        | "RCB" | "LB" | "RB" | "DEF" | "ZAG" | "LD" | "LE" | "SW" | "LIB" => Some(1),
        // Line 2: Defensive midfielders & Wing-backs
        "DM" | "DMC" | "DML" | "DMR" | "CDM" | "MD" | "MDC" | "MDE" | "MDD" | "VOL" | "WB"
        | "WBL" | "WBR" | "LWB" | "RWB" | "DA" | "DAE" | "DAD" | "AL" | "ALA" => Some(2),
        // Line 3: Central & wide midfielders
        "M" | "ML" | "MC" | "MR" | "ME" | "MCL" | "MCR" | "CM" | "LCM" | "RCM" | "LM" | "RM"
        | "WM" | "W" | "WL" | "WR" | "MID" => Some(3),
        // Line 4: Attacking midfielders, inside forwards & strikers
        "AM" | "AMC" | "AML" | "AMR" | "CAM" | "MO" | "MOC" | "MOE" | "MOD" | "LW" | "RW"
        | "PL" | "PLC" | "PLE" | "PLD" | "ST" | "STC" | "STL" | "STR" | "CF" | "SS" | "FW"
        | "FWD" | "ATT" | "AT" | "AV" | "ATA" | "F9" => Some(4),
        _ => None,
    };

    let Some(line) = line else {
        return fallback_1_4_3_3(idx);
    };
    let side = classify_side_order(base, paren_side);
    (line, side)
}

fn classify_side_order(base: &str, paren_side: &str) -> u8 {
    if !paren_side.is_empty() {
        return match paren_side {
            "L" | "E" => 0,
            "LC" | "CL" | "EC" | "CE" => 1,
            "C" => 2,
            "RC" | "CR" | "DC" | "CD" => 3,
            "R" | "D" => 4,
            _ => {
                if paren_side.contains('L') || paren_side.contains('E') {
                    0
                } else if paren_side.contains('R') || paren_side.contains('D') {
                    4
                } else {
                    2
                }
            }
        };
    }
    match base {
        "DL" | "DE" | "LB" | "LE" | "WBL" | "LWB" | "DAE" | "DML" | "MDE" | "ML" | "ME" | "LM"
        | "WL" | "AML" | "MOE" | "LW" | "STL" | "PLE" => 0,
        "DCL" | "DLC" | "LCB" | "MCL" | "LCM" => 1,
        "DCR" | "DRC" | "RCB" | "MCR" | "RCM" => 3,
        "DR" | "DD" | "RB" | "LD" | "WBR" | "RWB" | "DAD" | "DMR" | "MDD" | "MR" | "RM" | "WR"
        | "AMR" | "MOD" | "RW" | "STR" | "PLD" => 4,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn domain_boards_ingest_all_core_fm_screens() {
        let mut boards = DomainBoards::default();

        boards.ingest(
            "game_inbox_view",
            &json!({
                "message": {"index": 0, "title": "Staff Advice"},
                "sender": "Assistant Manager",
                "body": "Three training recommendations.",
                "actions": ["Open Training"],
                "advice": [{
                    "topic": "Training",
                    "items": [{"index": 0, "group": "Individual", "subject": "Antonio Silva", "advice": "Train Heading", "action": "Start Training"}]
                }]
            }),
        );
        let inbox = boards.inbox_detail.as_ref().unwrap();
        assert_eq!(inbox.actions, vec!["Open Training"]);
        assert_eq!(inbox.advice_items.len(), 1);
        assert_eq!(inbox.advice_items[0].subject, "Antonio Silva");

        boards.ingest(
            "game_team_sheet",
            &json!({
                "complete": true,
                "pitch": [{"selection_index": 0, "slot": "GK", "roles": ["SK"], "shirt": 1, "name": "Trubin", "rating": "7.10"}],
                "bench": [{"selection_index": 11, "slot": "S1", "roles": [], "shirt": 24, "name": "Soares"}],
                "left_out": [{"selection_index": null, "slot": null, "roles": [], "name": "Youth GK"}]
            }),
        );
        let sheet = boards.team_sheet.as_ref().unwrap();
        assert!(sheet.complete);
        assert_eq!(sheet.pitch[0].name, "Trubin");
        assert_eq!(sheet.bench[0].name, "Soares");
        assert_eq!(sheet.left_out[0].name, "Youth GK");

        boards.ingest(
            "game_tactic_effectiveness_read",
            &json!({
                "tactic_slots": [{"tactic_slot": 1, "name": "4-3-3 Press", "active": true}],
                "effectiveness": {"overall": {"min": 80, "max": 85}, "warnings": ["Low familiarity"]},
                "slots": [{
                    "slot": 0, "position": "GK", "player": "Trubin",
                    "current_role_fit": {"stars_min": 3.5, "stars_max": 4.0},
                    "in_possession_roles": [{"role_name": "Sweeper Keeper", "selected": true}],
                    "out_of_possession_roles": [{"role_name": "Goalkeeper", "selected": true}]
                }]
            }),
        );
        assert_eq!(boards.tactics.overall.as_deref(), Some("80–85"));
        assert_eq!(
            boards.tactics.slots[0].ip_role.as_deref(),
            Some("Sweeper Keeper")
        );

        boards.ingest(
            "game_standings_read",
            &json!({
                "competition": "Liga Portugal",
                "tables": [{"group": null, "rows": [{"position": "1", "team": "SL Benfica", "played": "10", "goal_difference": "+22", "points": "28"}]}]
            }),
        );
        assert_eq!(boards.club_career.standings[0].rows[0].team, "SL Benfica");

        boards.ingest(
            "game_staff_responsibilities_read",
            &json!({
                "responsibilities": [{"area": "training", "responsibility": "General Training", "person": "Bruno Lage", "action": "Take Control"}]
            }),
        );
        assert_eq!(boards.staff_training.responsibilities.len(), 1);
    }

    #[test]
    fn domain_boards_ingest_tactics_instructions_set_pieces_and_analytics() {
        let mut boards = DomainBoards::default();

        // Team instructions (both phases, then single-phase partial update preserves the other).
        boards.ingest(
            "game_team_instructions_read",
            &json!({
                "in_possession": [
                    {"index": 0, "value": "Ritmo Mais Alto", "editable": true},
                    {"index": 1, "value": "Passe Curto", "editable": true}
                ],
                "out_of_possession": [
                    {"index": 0, "value": "Pressão Alta", "editable": true}
                ]
            }),
        );
        assert_eq!(boards.team_instructions.in_possession.len(), 2);
        assert_eq!(
            boards.team_instructions.out_of_possession[0].value,
            "Pressão Alta"
        );
        boards.ingest(
            "game_team_instructions_read",
            &json!({
                "out_of_possession": [
                    {"index": 0, "value": "Bloco Médio", "editable": false}
                ]
            }),
        );
        assert_eq!(boards.team_instructions.in_possession.len(), 2);
        assert_eq!(
            boards.team_instructions.out_of_possession[0].value,
            "Bloco Médio"
        );
        assert!(!boards.team_instructions.out_of_possession[0].editable);

        // Opposition instructions
        boards.ingest(
            "game_opposition_instructions_read",
            &json!({
                "advisor": "Assistant Manager",
                "advice": "Press their playmaker tightly.",
                "advice_counter": "1/3",
                "count": 1,
                "players": [
                    {"player": "Gyokeres", "position": "PL (C)", "rating": "7.8", "editable": true}
                ]
            }),
        );
        let opp_ins = boards.opposition_instructions.as_ref().unwrap();
        assert_eq!(opp_ins.advisor.as_deref(), Some("Assistant Manager"));
        assert_eq!(opp_ins.players.len(), 1);
        assert_eq!(opp_ins.players[0].player, "Gyokeres");

        // Set piece routine
        boards.ingest(
            "game_set_piece_routine",
            &json!({
                "note": null,
                "side": "left",
                "preview": {"set_piece_type": "Cantos", "scenario": "attacking", "side": "left"},
                "routines": ["1", "2"],
                "current_routine": "1",
                "slots": [
                    {"slot": "A1", "area": "Attack", "category": "Aerial Threats", "instruction": "Atacar 1º Poste", "secondary": null},
                    {"slot": "D1", "area": "Back", "category": "Recovery Defenders", "instruction": "Ficar Atrás", "secondary": "Ficar Atrás"}
                ]
            }),
        );
        let routine = boards.set_pieces.routine.as_ref().unwrap();
        assert_eq!(routine.set_piece_type.as_deref(), Some("Cantos"));
        assert_eq!(routine.routines, vec!["1", "2"]);
        assert_eq!(routine.slots.len(), 2);
        assert_eq!(routine.slots[1].secondary.as_deref(), Some("Ficar Atrás"));

        // Set piece priorities (both `lists` and `after` mutation reply)
        boards.ingest(
            "game_set_piece_priorities",
            &json!({
                "changed": false,
                "set_piece_type": "Cantos",
                "scenario": "attacking",
                "lists": {
                    "category": "Aerial Threats",
                    "categories": ["Aerial Threats", "Creators"],
                    "ranking": [
                        {"rank": 1, "player": "Antonio Silva", "number": "4", "status": "XI", "ratings": {"Impulsão": "16"}}
                    ],
                    "category_order": [
                        {"rank": 1, "category": "Marcador", "fixed": true},
                        {"rank": 2, "category": "Aerial Threats", "fixed": false}
                    ]
                }
            }),
        );
        let prio = boards.set_pieces.priorities.as_ref().unwrap();
        assert_eq!(prio.category.as_deref(), Some("Aerial Threats"));
        assert_eq!(prio.ranking[0].player, "Antonio Silva");
        assert!(prio.category_order[0].fixed);

        // Set piece takers & penalties
        boards.ingest(
            "game_set_piece_takers_manage",
            &json!({
                "changed": false,
                "set_piece_type": "Cantos",
                "left_foot": [{"rank": "1", "player": "Di Maria"}],
                "right_foot": [{"rank": "1", "player": "Kokcu"}]
            }),
        );
        let takers = boards.set_pieces.takers.as_ref().unwrap();
        assert_eq!(takers.left_foot[0].player, "Di Maria");
        assert_eq!(takers.right_foot[0].player, "Kokcu");

        boards.ingest(
            "game_penalties_manage",
            &json!({
                "changed": false,
                "takers": [{"rank": "1", "player": "Di Maria"}, {"rank": "2", "player": "Pavlidis"}]
            }),
        );
        assert_eq!(boards.set_pieces.penalty_takers.len(), 2);
        assert_eq!(boards.set_pieces.penalty_takers[1].player, "Pavlidis");

        // Data Hub
        boards.ingest(
            "game_data_hub_read",
            &json!({
                "tab": "Conclusões Importantes",
                "tabs": ["Conclusões Importantes", "Último Jogo"],
                "summary": "Strong pressing output.",
                "radars": [{"title": "DESEMPENHO GLOBAL", "scope": "Liga", "verdict": "Acima da média", "stats": {"% Passe": "86,5"}}],
                "highlights": [{"title": "Ataque", "verdict": "Excelente", "comment": "Criam muitas ocasiões."}]
            }),
        );
        let hub = boards.data_hub.as_ref().unwrap();
        assert_eq!(hub.summary.as_deref(), Some("Strong pressing output."));
        assert_eq!(hub.radars.len(), 1);
        assert_eq!(hub.highlights[0].title, "Ataque");

        // Opposition report
        boards.ingest(
            "game_opposition_report_read",
            &json!({
                "tab": "Visão Geral",
                "tabs": ["Visão Geral", "Formação"],
                "next_match": {"opponent": "San Jose", "standing": "15º na MLS", "competition": "MLS", "venue": "Casa", "date": "7 Nov 2026", "time": "18:00"},
                "manager": {"name": "Steve Ralston", "preferred_formation": "4-2-3-1"},
                "notable_players": [{"player": "Timo Werner", "position": "PL (C)", "stat": "Mais Golos", "value": "14"}],
                "news": ["Eduard Lowen inelegivel"],
                "summary": "Um jogo disputado.",
                "radars": []
            }),
        );
        let opp_rep = boards.opposition_report.as_ref().unwrap();
        assert_eq!(opp_rep.opponent.as_deref(), Some("San Jose"));
        assert_eq!(opp_rep.manager_name.as_deref(), Some("Steve Ralston"));
        assert_eq!(opp_rep.notable_players[0].player, "Timo Werner");
    }

    #[test]
    fn domain_boards_ingest_transfers_scouting_and_training_intensity() {
        let mut boards = DomainBoards::default();

        // Transfer activity
        boards.ingest(
            "game_transfer_activity_read",
            &json!({
                "activity_tab": "Actividade (2)",
                "transfer_budget": "25M €",
                "wage_budget": "1,4M €/m",
                "empty": false,
                "entries": ["Player A", "Player B"],
                "selected_player": "Player A",
                "offers": [
                    {"club": "FC Porto", "kind": "Transferência", "terms": ["12M €", "15% revenda"], "status": "Pendente", "amount": "12M €"}
                ]
            }),
        );
        let act = boards.transfers.activity.as_ref().unwrap();
        assert_eq!(act.transfer_budget.as_deref(), Some("25M €"));
        assert_eq!(act.entries.len(), 2);
        assert_eq!(act.offers[0].club.as_deref(), Some("FC Porto"));
        assert_eq!(act.offers[0].terms.len(), 2);

        // Transfer clauses
        boards.ingest(
            "game_transfer_clauses_read",
            &json!({
                "tab": "all",
                "balance": "40M €",
                "available_budget": "20M €",
                "spent_this_season": "10M €",
                "count": 1,
                "clauses": [{"player": "Joao Neves", "clause": "20% revenda"}],
                "selected": {
                    "player": "Joao Neves",
                    "club": "PSG",
                    "items": [{"title": "Percentagem da próxima venda", "amount": "20%", "description": "20% do lucro"}]
                }
            }),
        );
        let clauses = boards.transfers.clauses.as_ref().unwrap();
        assert_eq!(clauses.clauses[0].player, "Joao Neves");
        assert_eq!(
            clauses.selected.as_ref().unwrap().club.as_deref(),
            Some("PSG")
        );

        // Transfer history
        boards.ingest(
            "game_transfer_history_read",
            &json!({
                "season": "2026/27",
                "in_count": 1,
                "in": [{"date": "1 Jul 2026", "player": "Pavlidis", "club": "AZ", "fee": "18M €"}],
                "out_count": 1,
                "out": [{"date": "5 Jul 2026", "player": "Rafa", "club": "Besiktas", "fee": "Livre"}]
            }),
        );
        let hist = boards.transfers.history.as_ref().unwrap();
        assert_eq!(hist.season.as_deref(), Some("2026/27"));
        assert_eq!(hist.incoming[0].player, "Pavlidis");
        assert_eq!(hist.outgoing[0].fee.as_deref(), Some("Livre"));

        // Scouting (all 4 sections)
        boards.ingest(
            "game_scouting_read",
            &json!({
                "section": "focuses",
                "header": "Focos de Recrutamento",
                "count": 1,
                "focuses": [{"name": "América do Sul", "results": "22 resultados", "count": 22}]
            }),
        );
        assert_eq!(boards.scouting.focuses[0].count, Some(22));

        boards.ingest(
            "game_scouting_read",
            &json!({
                "section": "assignments",
                "summary": "6 observadores activos",
                "scouts_count": 1,
                "scouts": [{"name": "Pedro Ferreira", "role": "Observador Chefe"}]
            }),
        );
        assert_eq!(boards.scouting.scouts[0].name, "Pedro Ferreira");

        boards.ingest(
            "game_scouting_read",
            &json!({
                "section": "range",
                "budget_remaining": "800m €",
                "selected": 1,
                "packages": [
                    {"index": 0, "name": "Europa", "cost": "250m €", "description": "Ligação europeia", "selected": false},
                    {"index": 1, "name": "Mundo", "cost": "600m €", "description": "Cobertura global", "selected": true}
                ]
            }),
        );
        assert_eq!(boards.scouting.range_selected, Some(1));
        assert!(boards.scouting.range_packages[1].selected);

        boards.ingest(
            "game_scouting_read",
            &json!({
                "section": "priorities",
                "scout": "Todos",
                "count": 1,
                "players": [{"player": "Wonderkid", "rank": "1º", "grade": "A+"}]
            }),
        );
        assert_eq!(boards.scouting.priorities[0].player, "Wonderkid");
        assert_eq!(boards.scouting.priorities[0].grade.as_deref(), Some("A+"));

        // Training intensity
        boards.ingest(
            "game_training_intensity_read",
            &json!({
                "count": 2,
                "bands": [
                    {"index": 0, "condition": "Muito Baixa", "intensity": "Sem Trabalho de Campo", "enabled": true},
                    {"index": 4, "condition": "Excelente", "intensity": "Intensidade Dupla", "enabled": true}
                ]
            }),
        );
        assert_eq!(boards.staff_training.intensity_bands.len(), 2);
        assert_eq!(
            boards.staff_training.intensity_bands[1].intensity,
            "Intensidade Dupla"
        );
    }

    #[test]
    fn pitch_lines_groups_portuguese_and_english_formations_into_five_lines() {
        let make_row = |idx: i64, slot: &str, name: &str| SheetPlayerRow {
            selection_index: Some(idx),
            slot: Some(slot.to_owned()),
            roles: vec![String::from("Role")],
            shirt: Some((idx + 1) as u32),
            name: name.to_owned(),
            positions: None,
            flag: None,
            rating: Some(String::from("7.0")),
        };

        // 4-2-3-1 in Portuguese labels (including tricky MD vs M (D) distinction)
        let pt_sheet = TeamSheetBoard {
            complete: true,
            pitch: vec![
                make_row(0, "GR", "Trubin"),
                make_row(1, "D (D)", "Bah"),
                make_row(2, "D (C)", "Antonio Silva"),
                make_row(3, "D (C)", "Otamendi"),
                make_row(4, "D (E)", "Carreras"),
                make_row(5, "MD", "Florentino"),
                make_row(6, "MD (C)", "Aursnes"),
                make_row(7, "MO (D)", "Di Maria"),
                make_row(8, "MO (C)", "Kokcu"),
                make_row(9, "MO (E)", "Aktürkoglu"),
                make_row(10, "PL (C)", "Pavlidis"),
            ],
            bench: Vec::new(),
            left_out: Vec::new(),
        };

        let lines = pitch_lines(&pt_sheet);
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0].len(), 1); // GK
        assert_eq!(lines[0][0].name, "Trubin");
        assert_eq!(lines[1].len(), 4); // DEF sorted left -> right
        assert_eq!(lines[1][0].name, "Carreras");
        assert_eq!(lines[1][3].name, "Bah");
        assert_eq!(lines[2].len(), 2); // DM/WB
        assert_eq!(lines[3].len(), 0); // MID/W
        assert_eq!(lines[4].len(), 4); // AM/FWD
        assert_eq!(lines[4][0].name, "Aktürkoglu");
        assert_eq!(lines[4][3].name, "Di Maria");

        // 3-5-2 in English labels
        let en_sheet = TeamSheetBoard {
            complete: true,
            pitch: vec![
                make_row(0, "GK", "Keeper"),
                make_row(1, "DC", "CB1"),
                make_row(2, "DC", "CB2"),
                make_row(3, "DC", "CB3"),
                make_row(4, "WBR", "RightWB"),
                make_row(5, "WBL", "LeftWB"),
                make_row(6, "MC", "Mid1"),
                make_row(7, "MC", "Mid2"),
                make_row(8, "M (D)", "RightMid"),
                make_row(9, "STL", "StrikerL"),
                make_row(10, "STR", "StrikerR"),
            ],
            bench: Vec::new(),
            left_out: Vec::new(),
        };
        let en_lines = pitch_lines(&en_sheet);
        assert_eq!(
            en_lines.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![1, 3, 2, 3, 2]
        );
        assert_eq!(en_lines[2][0].name, "LeftWB");
        assert_eq!(en_lines[2][1].name, "RightWB");
        assert_eq!(en_lines[3][2].name, "RightMid");
        assert_eq!(en_lines[4][0].name, "StrikerL");
        assert_eq!(en_lines[4][1].name, "StrikerR");
    }

    #[test]
    fn pitch_lines_falls_back_to_1_4_3_3_for_numeric_or_missing_slots() {
        let sheet = TeamSheetBoard {
            complete: true,
            pitch: (0..11)
                .map(|i| SheetPlayerRow {
                    selection_index: Some(i),
                    slot: Some(i.to_string()),
                    roles: Vec::new(),
                    shirt: Some((i + 1) as u32),
                    name: format!("Player {i}"),
                    positions: None,
                    flag: None,
                    rating: None,
                })
                .collect(),
            bench: Vec::new(),
            left_out: Vec::new(),
        };
        let lines = pitch_lines(&sheet);
        assert_eq!(
            lines.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![1, 4, 0, 3, 3]
        );
        assert_eq!(lines[0][0].name, "Player 0");

        // Also test `pitch_lines_from_tactics` both without positions (from game_roles_read) and with positions.
        let tactics_numeric = TacticsBoard {
            slots: (0..11)
                .map(|i| TacticPlayerSlotRow {
                    slot: i,
                    position: None,
                    player: Some(format!("Starter {i}")),
                    ip_role: Some(String::from("Role")),
                    oop_role: None,
                    stars: Some(String::from("4.0★")),
                })
                .collect(),
            ..TacticsBoard::default()
        };
        let tac_lines = pitch_lines_from_tactics(&tactics_numeric);
        assert_eq!(
            tac_lines.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![1, 4, 0, 3, 3]
        );
        assert_eq!(tac_lines[0][0].slot, "#1");
        assert_eq!(tac_lines[0][0].rating.as_deref(), Some("4.0★"));
    }
}
