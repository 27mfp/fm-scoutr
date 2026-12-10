//! Window-free parsers for rich interactive domain boards inside the Manage workspace.

use serde_json::Value;

macro_rules! board_structs {
    ($( $(#[$m:meta])* pub struct $name:ident { $( pub $f:ident : $t:ty ),* $(,)? } )+) => {
        $( #[derive(Clone, Debug, PartialEq, Eq)] $(#[$m])* pub struct $name { $( pub $f: $t ),* } )+
    };
}

board_structs! {
    pub struct InboxDetailBoard { pub index: i64, pub title: String, pub sender: Option<String>, pub body: Option<String>, pub actions: Vec<String>, pub advice_items: Vec<AdviceItemRow> }
    pub struct AdviceItemRow { pub index: usize, pub topic: Option<String>, pub group: String, pub subject: String, pub advice: Option<String>, pub action: Option<String>, pub done: Option<String> }
    pub struct TeamSheetBoard { pub complete: bool, pub pitch: Vec<SheetPlayerRow>, pub bench: Vec<SheetPlayerRow>, pub left_out: Vec<SheetPlayerRow> }
    pub struct SheetPlayerRow { pub selection_index: Option<i64>, pub slot: Option<String>, pub roles: Vec<String>, pub shirt: Option<u32>, pub name: String, pub positions: Option<String>, pub flag: Option<String>, pub rating: Option<String> }
    #[derive(Default)] pub struct MatchLiveBoard { pub clock: Option<String>, pub home_team: Option<String>, pub away_team: Option<String>, pub score: Option<String>, pub mentality: Option<String>, pub xg_home: Option<String>, pub xg_away: Option<String>, pub dugout_advice: Option<String>, pub team_talk_statements: Vec<TalkStatementRow>, pub shouts: Vec<String>, pub press_question: Option<String>, pub press_choices: Vec<PressChoiceRow> }
    pub struct TalkStatementRow { pub index: usize, pub text: String, pub recommended: bool }
    pub struct PressChoiceRow { pub index: usize, pub text: String }
    #[derive(Default)] pub struct TacticsBoard { pub tactic_slots: Vec<TacticSlotSummary>, pub overall: Option<String>, pub understanding: Option<String>, pub player_ability: Option<String>, pub buy_in: Option<String>, pub next_match: Option<String>, pub warnings: Vec<String>, pub slots: Vec<TacticPlayerSlotRow> }
    pub struct TacticSlotSummary { pub slot: u64, pub name: Option<String>, pub active: bool }
    pub struct TacticPlayerSlotRow { pub slot: i64, pub position: Option<String>, pub player: Option<String>, pub ip_role: Option<String>, pub oop_role: Option<String>, pub stars: Option<String> }
    #[derive(Default)] pub struct RecruitmentBoard { pub players: Vec<ScoutPlayerRow>, pub list_kind: &'static str, pub contract: Option<ContractBoard>, pub incoming_offer: Option<IncomingOfferBoard> }
    pub struct ScoutPlayerRow { pub name: String, pub age: Option<u32>, pub club: Option<String>, pub position: Option<String>, pub value: Option<String>, pub grade: Option<String>, pub recommendation: Option<String> }
    pub struct ContractBoard { pub person: Option<String>, pub job: Option<String>, pub says: Vec<String>, pub actions: Vec<String>, pub term_rows: Vec<(String, String)> }
    pub struct IncomingOfferBoard { pub kind: String, pub club: Option<String>, pub player: Option<String>, pub advice: Vec<String>, pub actions: Vec<String> }
    #[derive(Default)] pub struct SquadLiveBoard { pub captain: Option<String>, pub vice_captain: Option<String>, pub captain_candidates: Vec<String>, pub planner_season: Option<String>, pub planner_positions: Vec<(String, Option<String>)>, pub planner_selected_position: Option<String>, pub planner_ranked: Vec<String>, pub unhappy_summary: Option<String>, pub issues: Vec<(String, String)>, pub injuries: Vec<(String, String, String)> }
    #[derive(Default)] pub struct ClubCareerBoard { pub competition: Option<String>, pub standings: Vec<StandingTable>, pub board_grade: Option<String>, pub board_mood: Option<String>, pub supporters_mood: Option<String>, pub objectives: Vec<(String, String)>, pub board_requests: Vec<(Option<String>, String)>, pub jobs: Vec<JobMarketRow> }
    pub struct StandingTable { pub group: Option<String>, pub rows: Vec<StandingRow> }
    pub struct StandingRow { pub position: String, pub team: String, pub played: String, pub gd: String, pub points: String }
    pub struct JobMarketRow { pub club: String, pub competition: Option<String>, pub nation: Option<String>, pub available: bool, pub security: Option<String> }
    #[derive(Default)] pub struct StaffTrainingBoard { pub responsibilities: Vec<ResponsibilityRow>, pub individual_training: Vec<IndividualTrainingRow>, pub intensity_bands: Vec<TrainingIntensityBandRow>, pub mentoring_groups_present: bool, pub mentoring_actions: Vec<String>, pub mentoring_lines: Vec<String> }
    pub struct TrainingIntensityBandRow { pub index: usize, pub condition: String, pub intensity: String, pub enabled: bool }
    #[derive(Default)] pub struct TeamInstructionsBoard { pub in_possession: Vec<TeamInstructionTile>, pub out_of_possession: Vec<TeamInstructionTile> }
    pub struct TeamInstructionTile { pub index: usize, pub value: String, pub editable: bool }
    #[derive(Default)] pub struct OppositionInstructionsBoard { pub advisor: Option<String>, pub advice: Option<String>, pub advice_counter: Option<String>, pub players: Vec<OppositionPlayerRow> }
    pub struct OppositionPlayerRow { pub player: String, pub position: Option<String>, pub rating: Option<String>, pub editable: bool }
    #[derive(Default)] pub struct SetPiecesBoard { pub routine: Option<SetPieceRoutineBoard>, pub priorities: Option<SetPiecePrioritiesBoard>, pub takers: Option<SetPieceTakersBoard>, pub penalty_takers: Vec<RankedTakerRow> }
    pub struct SetPieceRoutineBoard { pub set_piece_type: Option<String>, pub scenario: Option<String>, pub side: Option<String>, pub routines: Vec<String>, pub current_routine: Option<String>, pub note: Option<String>, pub slots: Vec<SetPieceRoutineSlotRow> }
    pub struct SetPieceRoutineSlotRow { pub slot: String, pub area: Option<String>, pub category: Option<String>, pub instruction: String, pub secondary: Option<String> }
    pub struct SetPiecePrioritiesBoard { pub set_piece_type: Option<String>, pub scenario: Option<String>, pub category: Option<String>, pub categories: Vec<String>, pub ranking: Vec<SetPiecePriorityPlayerRow>, pub category_order: Vec<SetPieceCategoryOrderRow> }
    pub struct SetPiecePriorityPlayerRow { pub rank: usize, pub player: String, pub number: Option<String>, pub status: Option<String>, pub ratings: Vec<(String, String)> }
    pub struct SetPieceCategoryOrderRow { pub rank: usize, pub category: String, pub fixed: bool }
    pub struct SetPieceTakersBoard { pub set_piece_type: Option<String>, pub left_foot: Vec<RankedTakerRow>, pub right_foot: Vec<RankedTakerRow> }
    pub struct RankedTakerRow { pub rank: String, pub player: String }
    #[derive(Default)] pub struct TransfersBoard { pub activity: Option<TransferActivityBoard>, pub clauses: Option<TransferClausesBoard>, pub history: Option<TransferHistoryBoard> }
    pub struct TransferActivityBoard { pub activity_tab: Option<String>, pub dof_offers_tab: Option<String>, pub transfer_budget: Option<String>, pub wage_budget: Option<String>, pub potential_transfer_impact: Option<String>, pub potential_wage_impact: Option<String>, pub current_spending: Option<String>, pub empty: bool, pub entries: Vec<String>, pub selected_player: Option<String>, pub offers: Vec<TransferActivityOfferRow> }
    pub struct TransferActivityOfferRow { pub club: Option<String>, pub kind: Option<String>, pub terms: Vec<String>, pub status: Option<String>, pub amount: Option<String> }
    pub struct TransferClausesBoard { pub tab: Option<String>, pub balance: Option<String>, pub available_budget: Option<String>, pub spent_this_season: Option<String>, pub clauses: Vec<TransferClauseRow>, pub selected: Option<SelectedClauseDetail> }
    pub struct TransferClauseRow { pub player: String, pub clause: Option<String> }
    pub struct SelectedClauseDetail { pub player: Option<String>, pub club: Option<String>, pub items: Vec<ClauseDetailItem> }
    pub struct ClauseDetailItem { pub title: Option<String>, pub amount: Option<String>, pub description: Option<String> }
    pub struct TransferHistoryBoard { pub season: Option<String>, pub incoming: Vec<TransferHistoryRow>, pub outgoing: Vec<TransferHistoryRow> }
    pub struct TransferHistoryRow { pub date: Option<String>, pub player: String, pub club: Option<String>, pub fee: Option<String> }
    #[derive(Default)] pub struct ScoutingBoard { pub last_section: Option<String>, pub focuses_header: Option<String>, pub focuses: Vec<ScoutingFocusRow>, pub assignments_summary: Option<String>, pub scouts: Vec<ScoutAssignmentRow>, pub range_budget: Option<String>, pub range_selected: Option<usize>, pub range_packages: Vec<ScoutingRangePackageRow>, pub priorities_scout: Option<String>, pub priorities_empty_lines: Vec<String>, pub priorities: Vec<ScoutPriorityRow> }
    pub struct ScoutingFocusRow { pub index: usize, pub name: String, pub results: Option<String>, pub count: Option<u32> }
    pub struct ScoutAssignmentRow { pub name: String, pub role: Option<String> }
    pub struct ScoutingRangePackageRow { pub index: usize, pub name: String, pub cost: Option<String>, pub description: Option<String>, pub selected: bool }
    pub struct ScoutPriorityRow { pub rank: Option<String>, pub player: String, pub grade: Option<String> }
    pub struct AnalyticsRadarCard { pub title: String, pub scope: Option<String>, pub verdict: Option<String>, pub stats: Vec<(String, String)> }
    #[derive(Default)] pub struct DataHubBoard { pub tab: Option<String>, pub tabs: Vec<String>, pub summary: Option<String>, pub radars: Vec<AnalyticsRadarCard>, pub highlights: Vec<DataHubHighlightRow>, pub texts: Vec<String> }
    pub struct DataHubHighlightRow { pub title: String, pub verdict: String, pub comment: Option<String> }
    #[derive(Default)] pub struct OppositionReportBoard { pub tab: Option<String>, pub tabs: Vec<String>, pub opponent: Option<String>, pub standing: Option<String>, pub competition: Option<String>, pub venue: Option<String>, pub date: Option<String>, pub time: Option<String>, pub manager_name: Option<String>, pub manager_details: Vec<(String, String)>, pub notable_players: Vec<NotablePlayerRow>, pub news: Vec<String>, pub summary: Option<String>, pub radars: Vec<AnalyticsRadarCard>, pub texts: Vec<String> }
    pub struct NotablePlayerRow { pub player: String, pub position: Option<String>, pub stat: Option<String>, pub value: Option<String> }
    pub struct PitchNode { pub slot_index: Option<i64>, pub slot: String, pub name: String, pub shirt: Option<u32>, pub role: Option<String>, pub oop_role: Option<String>, pub rating: Option<String>, pub flag: Option<String>, pub side_order: u8 }
    pub struct ResponsibilityRow { pub area: String, pub responsibility: String, pub person: Option<String>, pub job: Option<String>, pub action: Option<String> }
    pub struct IndividualTrainingRow { pub player: String, pub ip_role: String, pub oop_role: String, pub focus: String, pub intensity: String }
}

/// A projection of the visible MCP result. Never look up staff/players in the save catalog:
/// for these panels an unrendered value is unknown, even when a save has been imported.
#[derive(Clone, Debug, Default)]
pub struct LiveReadout {
    pub lines: Vec<(String, String)>,
    pub notes: Vec<String>,
    pub partial: bool,
    pub preview: bool,
}

impl LiveReadout {
    fn from_tool(tool: &str, v: &Value) -> Option<(&'static str, Self)> {
        let detail = |row: &Value, fields: &[&str]| {
            fields
                .iter()
                .filter_map(|k| si(row.get(k)))
                .collect::<Vec<_>>()
                .join(" · ")
        };
        let mut r = Self::default();
        let name = match tool {
            "game_staff_read" | "game_staff_search" => {
                for row in arr(v, "staff")? {
                    if let Some(name) = s(row, "name") {
                        r.lines.push((name, sv(row, "visible_cells").join(" · ")));
                    }
                }
                r.notes.extend(s(v, "note"));
                if tool == "game_staff_read" {
                    "game_staff_read"
                } else {
                    "game_staff_search"
                }
            }
            "game_player_search" => {
                for row in arr(v, "players")? {
                    if let Some(name) = s(row, "name") {
                        r.lines
                            .push((name, detail(row, &["position", "club", "age", "wage"])));
                    }
                }
                r.notes.extend(s(v, "quick_filter_label"));
                "game_player_search"
            }
            "game_internationals_read" => {
                for row in arr(v, "players")? {
                    if let Some(name) = s(row, "player") {
                        r.lines.push((
                            name,
                            detail(row, &["nation", "competition", "squad", "instructions"]),
                        ));
                    }
                }
                r.partial = v["complete"] == false;
                "game_internationals_read"
            }
            "game_internationals_manage" => {
                if let Some(player) = s(v, "player") {
                    r.lines.push((
                        player,
                        detail(
                            v,
                            &["instruction", "instructions", "selected_preview", "current"],
                        ),
                    ));
                }
                for opt in arr_or(v, "options") {
                    if let Some(label) = s(opt, "label") {
                        r.lines
                            .push((label, if opt["current"] == true { "✓" } else { "" }.into()));
                    }
                }
                "game_internationals_manage"
            }
            "game_youth_candidates_read" => {
                r.notes.extend(s(v, "preview_title"));
                r.notes
                    .extend(s(v, "verdict_text").or_else(|| s(v, "verdict")));
                r.lines.extend(
                    sv(v, "candidates")
                        .into_iter()
                        .map(|name| (name, String::new())),
                );
                for row in arr_or(v, "preview") {
                    if let Some(pos) = s(row, "position") {
                        r.lines.push((pos, detail(row, &["grade", "prospects"])));
                    }
                }
                "game_youth_candidates_read"
            }
            "game_preferences_set" => {
                r.preview = v["dry_run"] == true;
                if r.preview {
                    r.notes.extend(s(&v["planned"], "language"));
                } else if v["verified"] == true
                    && let Some(language) = s(v, "language")
                {
                    r.lines.push((language, "✓".into()));
                }
                "game_preferences_set"
            }
            "game_meeting" => {
                r.preview = v["dry_run"] == true;
                r.notes.extend(sv(v, "prompts"));
                for group in arr_or(v, "groups") {
                    for opt in arr_or(group, "options") {
                        if let Some(label) = s(opt, "label") {
                            r.lines.push((label, detail(group, &["title"])));
                        }
                    }
                }
                for round in arr_or(v, "transcript") {
                    if let Some(chosen) = s(&round["chosen"], "label") {
                        r.lines.push((chosen, sv(round, "prompts").join(" · ")));
                    }
                }
                r.notes.extend(s(v, "ended_with"));
                r.notes.extend(s(v, "next_step"));
                "game_meeting"
            }
            "game_advance" => {
                r.preview = v["dry_run"] == true;
                r.notes.extend(s(v, "stopped"));
                r.notes.extend(s(&v["blocker"], "title"));
                r.notes.extend(s(v, "next_step"));
                "game_advance"
            }
            _ => return None,
        };
        Some((name, r))
    }
}

#[derive(Clone, Debug, Default)]
pub struct DomainBoards {
    pub live_results: std::collections::BTreeMap<&'static str, LiveReadout>,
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

macro_rules! set_rows {
    ($v:expr, $k:literal => $dst:expr, $f:expr) => {
        if let Some(xs) = arr($v, $k) {
            $dst = xs.iter().filter_map($f).collect();
        }
    };
    (@i $v:expr, $k:literal => $dst:expr, $f:expr) => {
        if let Some(xs) = arr($v, $k) {
            $dst = xs
                .iter()
                .enumerate()
                .filter_map(|(i, x)| ($f)(i, x))
                .collect();
        }
    };
}

impl DomainBoards {
    pub fn ingest(&mut self, action_name: &str, v: &Value) {
        if let Some((name, report)) = LiveReadout::from_tool(action_name, v) {
            self.live_results.insert(name, report);
            return;
        }
        match action_name {
            "game_inbox_view" => self.inbox_detail = parse_inbox_detail(v),
            "game_team_sheet" => self.team_sheet = parse_team_sheet(v),
            "game_match_stats_read" => {
                let m = &mut self.match_live;
                (
                    m.clock,
                    m.home_team,
                    m.away_team,
                    m.score,
                    m.mentality,
                    m.dugout_advice,
                ) = (
                    s(v, "clock"),
                    s(v, "home_team"),
                    s(v, "away_team"),
                    s(v, "score"),
                    s(v, "mentality"),
                    s(v, "dugout_advice"),
                );
                if let Some(xg) = v.get("xg") {
                    (m.xg_home, m.xg_away) = (s(xg, "home"), s(xg, "away"));
                }
            }
            "game_team_talk" => {
                if let Some(t) = v.get("team_talk") {
                    set_rows! { t, "statements" => self.match_live.team_talk_statements, |x| Some(TalkStatementRow { index: u(x, "index")?, text: s(x, "text")?, recommended: b(x, "assistant_recommended", false) }) }
                }
            }
            "game_match_shout" => {
                if v.get("available").is_some() {
                    self.match_live.shouts = sv(v, "available");
                }
            }
            "game_press_conference" => {
                self.match_live.press_question = s(v, "question");
                self.match_live.press_choices = map_arr(v, "choices", |x| {
                    Some(PressChoiceRow {
                        index: u(x, "index")?,
                        text: s(x, "text")?,
                    })
                });
            }
            "game_tactic_effectiveness_read" => parse_tactic_effectiveness(v, &mut self.tactics),
            "game_roles_read" => {
                set_rows! { @i v, "slots" => self.tactics.slots, |fb, x| Some(TacticPlayerSlotRow { slot: i64_at(x, "slot").unwrap_or(fb as i64), position: None, player: s(x, "person"), ip_role: x.get("in_possession").and_then(|p| s(p, "role")), oop_role: x.get("out_of_possession").and_then(|p| s(p, "role")), stars: None }) }
            }
            "game_team_instructions_read" => {
                set_rows! { @i v, "in_possession" => self.team_instructions.in_possession, |fb, x| Some(TeamInstructionTile { index: u(x, "index").unwrap_or(fb), value: s(x, "value")?, editable: b(x, "editable", false) }) }
                set_rows! { @i v, "out_of_possession" => self.team_instructions.out_of_possession, |fb, x| Some(TeamInstructionTile { index: u(x, "index").unwrap_or(fb), value: s(x, "value")?, editable: b(x, "editable", false) }) }
            }
            "game_opposition_instructions_read" => {
                self.opposition_instructions = parse_opposition_instructions(v)
            }
            "game_set_piece_routine" => self.set_pieces.routine = parse_set_piece_routine(v),
            "game_set_piece_priorities" => {
                if let Some(p) = parse_set_piece_priorities(v) {
                    self.set_pieces.priorities = Some(p);
                }
            }
            "game_set_piece_takers_manage" => {
                if let Some(t) = parse_set_piece_takers(v) {
                    self.set_pieces.takers = Some(t);
                }
            }
            "game_penalties_manage" => {
                if v.get("takers").is_some() {
                    self.set_pieces.penalty_takers = parse_ranked_takers(v, "takers");
                }
            }
            "game_data_hub_read" => self.data_hub = parse_data_hub(v),
            "game_opposition_report_read" => self.opposition_report = parse_opposition_report(v),
            "game_recruitment_read" => {
                parse_recruitment_list(v, "scout_reports", "Scout Reports", &mut self.recruitment)
            }
            "game_shortlist_read" => {
                parse_recruitment_list(v, "players", "Live Shortlist", &mut self.recruitment)
            }
            "game_scouting_read" => parse_scouting(v, &mut self.scouting),
            "game_transfer_activity_read" => self.transfers.activity = parse_transfer_activity(v),
            "game_transfer_clauses_read" => self.transfers.clauses = parse_transfer_clauses(v),
            "game_transfer_history_read" => self.transfers.history = parse_transfer_history(v),
            "game_contract_negotiate" => self.recruitment.contract = parse_contract(v),
            "game_trade_offer" => self.recruitment.incoming_offer = parse_incoming_offer(v),
            "game_captains_manage" => {
                if !b(v, "dry_run", false) {
                    if any_key(v, "captain vice_captain") {
                        (self.squad.captain, self.squad.vice_captain) =
                            (s(v, "captain"), s(v, "vice_captain"));
                    }
                    set_rows! { v, "candidates" => self.squad.captain_candidates, |x| s(x, "player") }
                }
            }
            "game_squad_planner_read" => {
                (
                    self.squad.planner_season,
                    self.squad.planner_selected_position,
                    self.squad.planner_ranked,
                ) = (
                    s(v, "season"),
                    s(v, "selected_position"),
                    sv(v, "ranked_players"),
                );
                set_rows! { v, "positions" => self.squad.planner_positions, |p| Some((s(p, "position")?, s(p, "ability"))) }
            }
            "game_squad_dynamics_read" => {
                self.squad.unhappy_summary = s(v, "unhappy_summary");
                set_rows! { v, "issues" => self.squad.issues, |x| Some((s(x, "player")?, so(x, "reason", "Issue"))) }
            }
            "game_medical_read" => {
                set_rows! { v, "injuries" => self.squad.injuries, |x| Some((s(x, "player")?, so(x, "injury", "Injured"), s(x, "returns_in").or_else(|| s(x, "duration")).unwrap_or_else(|| "—".into()))) }
            }
            "game_standings_read" => parse_standings(v, &mut self.club_career),
            "game_club_vision_read" => {
                (
                    self.club_career.board_grade,
                    self.club_career.board_mood,
                    self.club_career.supporters_mood,
                ) = (
                    s(v, "board_grade"),
                    s(v, "board_mood"),
                    s(v, "supporters_mood"),
                );
                set_rows! { v, "objectives" => self.club_career.objectives, |o| Some((s(o, "objective")?, s(o, "progress").or_else(|| s(o, "importance")).unwrap_or_else(|| "—".into()))) }
            }
            "game_board_request_make" => {
                set_rows! { v, "requests" => self.club_career.board_requests, |x| Some((s(x, "category"), s(x, "request")?)) }
            }
            "game_job_market_read" => {
                set_rows! { v, "jobs" => self.club_career.jobs, |j| Some(JobMarketRow { club: s(j, "club")?, competition: s(j, "competition"), nation: s(j, "nation"), available: b(j, "available", false), security: s(j, "security") }) }
            }
            "game_staff_responsibilities_read" => {
                set_rows! { v, "responsibilities" => self.staff_training.responsibilities, |r| Some(ResponsibilityRow { area: so(r, "area", "staff"), responsibility: s(r, "responsibility")?, person: s(r, "person"), job: s(r, "job"), action: s(r, "action") }) }
            }
            "game_individual_training_read" => {
                set_rows! { v, "players" => self.staff_training.individual_training, |p| Some(IndividualTrainingRow { player: s(p, "player")?, ip_role: so(p, "in_possession_role", "—"), oop_role: so(p, "out_of_possession_role", "—"), focus: so(p, "additional_focus", "—"), intensity: so(p, "intensity", "—") }) }
            }
            "game_training_intensity_read" => {
                set_rows! { @i v, "bands" => self.staff_training.intensity_bands, |fb, x| Some(TrainingIntensityBandRow { index: u(x, "index").unwrap_or(fb), condition: s(x, "condition")?, intensity: so(x, "intensity", "—"), enabled: b(x, "enabled", true) }) }
            }
            "game_mentoring_manage" => {
                if let Some(h) = v["has_groups"].as_bool() {
                    self.staff_training.mentoring_groups_present = h;
                }
                if v.get("actions").is_some() {
                    self.staff_training.mentoring_actions = sv(v, "actions");
                }
                if v.get("texts").is_some() {
                    self.staff_training.mentoring_lines = sv(v, "texts");
                }
            }
            _ => {}
        }
    }
}

fn s(v: &Value, k: &str) -> Option<String> {
    v[k].as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}
fn so(v: &Value, k: &str, d: &str) -> String {
    s(v, k).unwrap_or_else(|| d.into())
}
fn u(v: &Value, k: &str) -> Option<usize> {
    v[k].as_u64().map(|n| n as usize)
}
fn u32_at(v: &Value, k: &str) -> Option<u32> {
    v[k].as_u64().map(|n| n as u32)
}
fn i64_at(v: &Value, k: &str) -> Option<i64> {
    v[k].as_i64()
}
fn b(v: &Value, k: &str, d: bool) -> bool {
    v[k].as_bool().unwrap_or(d)
}
fn arr<'a>(v: &'a Value, k: &str) -> Option<&'a [Value]> {
    v[k].as_array().map(Vec::as_slice)
}
fn arr_or<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    arr(v, k).unwrap_or(&[])
}
fn any_key(v: &Value, keys: &str) -> bool {
    keys.split(' ').any(|k| v.get(k).is_some())
}
fn map_arr<T>(v: &Value, k: &str, f: impl FnMut(&Value) -> Option<T>) -> Vec<T> {
    arr_or(v, k).iter().filter_map(f).collect()
}
fn map_arr_i<T>(v: &Value, k: &str, mut f: impl FnMut(usize, &Value) -> Option<T>) -> Vec<T> {
    arr_or(v, k)
        .iter()
        .enumerate()
        .filter_map(|(i, x)| f(i, x))
        .collect()
}
fn si(val: Option<&Value>) -> Option<String> {
    match val? {
        Value::String(t) if !t.trim().is_empty() => Some(t.trim().into()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
fn sv(v: &Value, k: &str) -> Vec<String> {
    map_arr(v, k, |x| si(Some(x)))
}
fn kv_map(v: &Value, k: &str) -> Vec<(String, String)> {
    v[k].as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), si(Some(v))?)))
                .collect()
        })
        .unwrap_or_default()
}
fn score_range(val: Option<&Value>) -> Option<String> {
    let o = val?.as_object()?;
    if let Some(exact) = o.get("value").and_then(Value::as_i64) {
        return Some(exact.to_string());
    }
    let (min, max) = (o.get("min")?.as_i64()?, o.get("max")?.as_i64()?);
    Some(if min == max {
        min.to_string()
    } else {
        format!("{min}–{max}")
    })
}
fn star_range(val: Option<&Value>) -> Option<String> {
    let o = val?.as_object()?;
    let (min, max) = (o.get("stars_min")?.as_f64()?, o.get("stars_max")?.as_f64()?);
    Some(if (min - max).abs() < 0.01 {
        format!("{min:.1}★")
    } else {
        format!("{min:.1}–{max:.1}★")
    })
}

pub fn parse_inbox_detail(v: &Value) -> Option<InboxDetailBoard> {
    let msg = v.get("message")?;
    let index = msg.get("index")?.as_i64()?;
    let mut advice_items = Vec::new();
    for card in arr_or(v, "advice") {
        let topic = s(card, "topic");
        advice_items.extend(map_arr(card, "items", |it| {
            Some(AdviceItemRow {
                index: u(it, "index")?,
                topic: topic.clone(),
                group: so(it, "group", ""),
                subject: so(it, "subject", "Item"),
                advice: s(it, "advice"),
                action: s(it, "action"),
                done: s(it, "done"),
            })
        }));
    }
    Some(InboxDetailBoard {
        index,
        title: s(msg, "title").unwrap_or_else(|| format!("Message #{index}")),
        sender: s(v, "sender"),
        body: s(v, "body"),
        actions: sv(v, "actions"),
        advice_items,
    })
}

fn parse_sheet_rows(v: &Value, k: &str) -> Vec<SheetPlayerRow> {
    map_arr(v, k, |r| {
        Some(SheetPlayerRow {
            selection_index: i64_at(r, "selection_index"),
            slot: s(r, "slot"),
            roles: sv(r, "roles"),
            shirt: u32_at(r, "shirt"),
            name: so(r, "name", "Unknown"),
            positions: s(r, "positions"),
            flag: s(r, "flag"),
            rating: s(r, "rating"),
        })
    })
}

pub fn parse_team_sheet(v: &Value) -> Option<TeamSheetBoard> {
    any_key(v, "pitch bench").then(|| TeamSheetBoard {
        complete: b(v, "complete", false),
        pitch: parse_sheet_rows(v, "pitch"),
        bench: parse_sheet_rows(v, "bench"),
        left_out: parse_sheet_rows(v, "left_out"),
    })
}

fn parse_tactic_effectiveness(v: &Value, board: &mut TacticsBoard) {
    set_rows! { v, "tactic_slots" => board.tactic_slots, |x| Some(TacticSlotSummary { slot: x.get("tactic_slot")?.as_u64()?, name: s(x, "name"), active: b(x, "active", false) }) }
    if let Some(eff) = v.get("effectiveness") {
        let sub = |k: &str| score_range(eff.get(k).and_then(|u| u.get("overall")));
        (
            board.overall,
            board.understanding,
            board.player_ability,
            board.buy_in,
            board.next_match,
            board.warnings,
        ) = (
            score_range(eff.get("overall")),
            sub("understanding"),
            sub("player_ability"),
            sub("player_buy_in"),
            sub("next_match"),
            sv(eff, "warnings"),
        );
    }
    let sel = |item: &Value, k: &str| {
        arr_or(item, k)
            .iter()
            .find(|x| b(x, "selected", false))
            .and_then(|x| s(x, "role_name"))
    };
    set_rows! { @i v, "slots" => board.slots, |fb, x| Some(TacticPlayerSlotRow { slot: i64_at(x, "slot").unwrap_or(fb as i64), position: s(x, "position"), player: s(x, "player"), ip_role: sel(x, "in_possession_roles"), oop_role: sel(x, "out_of_possession_roles"), stars: star_range(x.get("current_role_fit")) }) }
}

fn parse_recruitment_list(v: &Value, key: &str, kind: &'static str, board: &mut RecruitmentBoard) {
    let Some(items) = arr(v, key) else { return };
    board.list_kind = kind;
    board.players = items
        .iter()
        .filter_map(|r| {
            Some(ScoutPlayerRow {
                name: so(r, "name", "Unknown"),
                age: u32_at(r, "age"),
                club: s(r, "club"),
                position: s(r, "positions").or_else(|| s(r, "position")),
                value: s(r, "value").or_else(|| s(r, "estimated_value")),
                grade: si(r.get("grade")).or_else(|| s(r, "recommendation_grade")),
                recommendation: s(r, "recommendation"),
            })
        })
        .collect();
}

fn parse_contract(v: &Value) -> Option<ContractBoard> {
    any_key(v, "person term_rows").then(|| ContractBoard {
        person: s(v, "person"),
        job: s(v, "job"),
        says: sv(v, "says"),
        actions: sv(v, "actions"),
        term_rows: map_arr(v, "term_rows", |r| {
            Some((s(r, "term")?, so(r, "value", "—")))
        }),
    })
}

fn parse_incoming_offer(v: &Value) -> Option<IncomingOfferBoard> {
    let src = v.get("offer").unwrap_or(v);
    Some(IncomingOfferBoard {
        kind: s(src, "kind")?,
        club: s(src, "club"),
        player: s(src, "player"),
        advice: sv(src, "advice"),
        actions: sv(src, "actions"),
    })
}

fn parse_standings(v: &Value, board: &mut ClubCareerBoard) {
    board.competition = s(v, "competition");
    set_rows! { v, "tables" => board.standings, |t| Some(StandingTable { group: s(t, "group"), rows: map_arr(t, "rows", |r| Some(StandingRow { position: so(r, "position", "—"), team: so(r, "team", "—"), played: so(r, "played", "—"), gd: so(r, "goal_difference", "—"), points: so(r, "points", "—") })) }) }
}

pub fn parse_opposition_instructions(v: &Value) -> Option<OppositionInstructionsBoard> {
    let players = arr(v, "players")?
        .iter()
        .filter_map(|x| {
            Some(OppositionPlayerRow {
                player: s(x, "player")?,
                position: s(x, "position"),
                rating: s(x, "rating"),
                editable: b(x, "editable", false),
            })
        })
        .collect();
    Some(OppositionInstructionsBoard {
        advisor: s(v, "advisor"),
        advice: s(v, "advice"),
        advice_counter: s(v, "advice_counter"),
        players,
    })
}

pub fn parse_set_piece_routine(v: &Value) -> Option<SetPieceRoutineBoard> {
    any_key(v, "slots routines").then(|| {
        let p = v.get("preview");
        let ps = |k| p.and_then(|x| s(x, k)).or_else(|| s(v, k));
        SetPieceRoutineBoard {
            set_piece_type: ps("set_piece_type"),
            scenario: ps("scenario"),
            side: s(v, "side"),
            routines: sv(v, "routines"),
            current_routine: si(v.get("current_routine")),
            note: s(v, "note"),
            slots: map_arr(v, "slots", |x| {
                Some(SetPieceRoutineSlotRow {
                    slot: s(x, "slot")?,
                    area: s(x, "area"),
                    category: s(x, "category"),
                    instruction: so(x, "instruction", "—"),
                    secondary: s(x, "secondary"),
                })
            }),
        }
    })
}

pub fn parse_set_piece_priorities(v: &Value) -> Option<SetPiecePrioritiesBoard> {
    let lists = v.get("after").or_else(|| v.get("lists"))?;
    Some(SetPiecePrioritiesBoard {
        set_piece_type: s(v, "set_piece_type"),
        scenario: s(v, "scenario"),
        category: s(lists, "category"),
        categories: sv(lists, "categories"),
        ranking: map_arr_i(lists, "ranking", |fb, x| {
            Some(SetPiecePriorityPlayerRow {
                rank: u(x, "rank").unwrap_or(fb + 1),
                player: s(x, "player")?,
                number: si(x.get("number")),
                status: s(x, "status"),
                ratings: kv_map(x, "ratings"),
            })
        }),
        category_order: map_arr_i(lists, "category_order", |fb, x| {
            Some(SetPieceCategoryOrderRow {
                rank: u(x, "rank").unwrap_or(fb + 1),
                category: s(x, "category")?,
                fixed: b(x, "fixed", false),
            })
        }),
    })
}

fn parse_ranked_takers(v: &Value, k: &str) -> Vec<RankedTakerRow> {
    map_arr_i(v, k, |fb, x| {
        Some(RankedTakerRow {
            rank: si(x.get("rank")).unwrap_or_else(|| (fb + 1).to_string()),
            player: s(x, "player")?,
        })
    })
}

pub fn parse_set_piece_takers(v: &Value) -> Option<SetPieceTakersBoard> {
    any_key(v, "left_foot right_foot").then(|| SetPieceTakersBoard {
        set_piece_type: s(v, "set_piece_type"),
        left_foot: parse_ranked_takers(v, "left_foot"),
        right_foot: parse_ranked_takers(v, "right_foot"),
    })
}

pub fn parse_transfer_activity(v: &Value) -> Option<TransferActivityBoard> {
    any_key(v, "entries offers transfer_budget").then(|| {
        let entries = sv(v, "entries");
        let empty = b(v, "empty", entries.is_empty());
        TransferActivityBoard {
            activity_tab: s(v, "activity_tab"),
            dof_offers_tab: s(v, "dof_offers_tab"),
            transfer_budget: s(v, "transfer_budget"),
            wage_budget: s(v, "wage_budget"),
            potential_transfer_impact: s(v, "potential_transfer_impact"),
            potential_wage_impact: s(v, "potential_wage_impact"),
            current_spending: s(v, "current_spending"),
            empty,
            entries,
            selected_player: s(v, "selected_player"),
            offers: map_arr(v, "offers", |x| {
                Some(TransferActivityOfferRow {
                    club: s(x, "club"),
                    kind: s(x, "kind"),
                    terms: sv(x, "terms"),
                    status: s(x, "status"),
                    amount: s(x, "amount"),
                })
            }),
        }
    })
}

pub fn parse_transfer_clauses(v: &Value) -> Option<TransferClausesBoard> {
    let clauses = arr(v, "clauses")?
        .iter()
        .filter_map(|x| {
            Some(TransferClauseRow {
                player: s(x, "player")?,
                clause: s(x, "clause"),
            })
        })
        .collect();
    let selected = v.get("selected").filter(|x| x.is_object()).and_then(|sel| {
        let items = map_arr(sel, "items", |it| {
            Some(ClauseDetailItem {
                title: s(it, "title"),
                amount: s(it, "amount"),
                description: s(it, "description"),
            })
        });
        let (player, club) = (s(sel, "player"), s(sel, "club"));
        (player.is_some() || club.is_some() || !items.is_empty()).then_some(SelectedClauseDetail {
            player,
            club,
            items,
        })
    });
    Some(TransferClausesBoard {
        tab: s(v, "tab"),
        balance: s(v, "balance"),
        available_budget: s(v, "available_budget"),
        spent_this_season: s(v, "spent_this_season"),
        clauses,
        selected,
    })
}

pub fn parse_transfer_history(v: &Value) -> Option<TransferHistoryBoard> {
    let rows = |k| {
        map_arr(v, k, |x| {
            Some(TransferHistoryRow {
                date: s(x, "date"),
                player: s(x, "player")?,
                club: s(x, "club"),
                fee: s(x, "fee"),
            })
        })
    };
    any_key(v, "in out").then(|| TransferHistoryBoard {
        season: s(v, "season"),
        incoming: rows("in"),
        outgoing: rows("out"),
    })
}

fn parse_scouting(v: &Value, b_sc: &mut ScoutingBoard) {
    let Some(section) = s(v, "section") else {
        return;
    };
    b_sc.last_section = Some(section.clone());
    match section.as_str() {
        "focuses" => {
            b_sc.focuses_header = s(v, "header");
            set_rows! { @i v, "focuses" => b_sc.focuses, |i, x| Some(ScoutingFocusRow { index: i, name: s(x, "name")?, results: s(x, "results"), count: u32_at(x, "count") }) }
        }
        "assignments" => {
            b_sc.assignments_summary = s(v, "summary");
            set_rows! { v, "scouts" => b_sc.scouts, |x| Some(ScoutAssignmentRow { name: s(x, "name")?, role: s(x, "role") }) }
        }
        "range" => {
            (b_sc.range_budget, b_sc.range_selected) = (s(v, "budget_remaining"), u(v, "selected"));
            let sel = b_sc.range_selected;
            set_rows! { @i v, "packages" => b_sc.range_packages, |fb, x| { let index = u(x, "index").unwrap_or(fb); Some(ScoutingRangePackageRow { index, name: s(x, "name")?, cost: s(x, "cost"), description: s(x, "description"), selected: b(x, "selected", sel == Some(index)) }) } }
        }
        "priorities" => {
            (b_sc.priorities_scout, b_sc.priorities_empty_lines) = (s(v, "scout"), sv(v, "lines"));
            set_rows! { v, "players" => b_sc.priorities, |x| Some(ScoutPriorityRow { rank: si(x.get("rank")), player: s(x, "player")?, grade: s(x, "grade") }) }
        }
        _ => {}
    }
}

fn parse_radars(v: &Value) -> Vec<AnalyticsRadarCard> {
    map_arr(v, "radars", |x| {
        Some(AnalyticsRadarCard {
            title: s(x, "title")?,
            scope: s(x, "scope"),
            verdict: s(x, "verdict"),
            stats: kv_map(x, "stats"),
        })
    })
}

pub fn parse_data_hub(v: &Value) -> Option<DataHubBoard> {
    any_key(v, "tab radars highlights texts").then(|| DataHubBoard {
        tab: s(v, "tab"),
        tabs: sv(v, "tabs"),
        summary: s(v, "summary"),
        radars: parse_radars(v),
        texts: sv(v, "texts"),
        highlights: map_arr(v, "highlights", |x| {
            Some(DataHubHighlightRow {
                title: s(x, "title")?,
                verdict: so(x, "verdict", "—"),
                comment: s(x, "comment"),
            })
        }),
    })
}

pub fn parse_opposition_report(v: &Value) -> Option<OppositionReportBoard> {
    any_key(v, "tab next_match manager texts").then(|| {
        let (nm, mgr) = (v.get("next_match"), v["manager"].as_object());
        let ns = |k| nm.and_then(|m| s(m, k));
        OppositionReportBoard {
            tab: s(v, "tab"),
            tabs: sv(v, "tabs"),
            opponent: ns("opponent"),
            standing: ns("standing"),
            competition: ns("competition"),
            venue: ns("venue"),
            date: ns("date"),
            time: ns("time"),
            manager_name: mgr.and_then(|m| m.get("name")?.as_str().map(str::to_owned)),
            manager_details: mgr
                .map(|m| {
                    m.iter()
                        .filter(|(k, _)| k.as_str() != "name")
                        .filter_map(|(k, x)| Some((k.clone(), si(Some(x))?)))
                        .collect()
                })
                .unwrap_or_default(),
            notable_players: map_arr(v, "notable_players", |x| {
                Some(NotablePlayerRow {
                    player: s(x, "player")?,
                    position: s(x, "position"),
                    stat: s(x, "stat"),
                    value: s(x, "value"),
                })
            }),
            news: sv(v, "news"),
            summary: s(v, "summary"),
            radars: parse_radars(v),
            texts: sv(v, "texts"),
        }
    })
}

fn build_pitch_lines(nodes: impl Iterator<Item = (usize, PitchNode)>) -> Vec<Vec<PitchNode>> {
    let mut lines = vec![Vec::new(); 5];
    for (line, node) in nodes {
        lines[line].push(node);
    }
    for line in &mut lines {
        line.sort_by_key(|n| n.side_order);
    }
    lines
}

pub fn pitch_lines(sheet: &TeamSheetBoard) -> Vec<Vec<PitchNode>> {
    build_pitch_lines(sheet.pitch.iter().take(11).enumerate().map(|(idx, r)| {
        let (line, side_order) = classify_pitch_slot(r.slot.as_deref().unwrap_or(""), idx);
        let slot = r
            .slot
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("#{}", idx + 1));
        (
            line,
            PitchNode {
                slot_index: r.selection_index.or(Some(idx as i64)),
                slot,
                name: r.name.clone(),
                shirt: r.shirt,
                role: r.roles.first().cloned(),
                oop_role: r.roles.get(1).cloned(),
                rating: r.rating.clone(),
                flag: r.flag.clone(),
                side_order,
            },
        )
    }))
}

pub fn pitch_lines_from_tactics(tactics: &TacticsBoard) -> Vec<Vec<PitchNode>> {
    build_pitch_lines(tactics.slots.iter().take(11).enumerate().map(|(idx, r)| {
        let (line, side_order) = classify_pitch_slot(r.position.as_deref().unwrap_or(""), idx);
        let slot = r
            .position
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("#{}", r.slot + 1));
        (
            line,
            PitchNode {
                slot_index: Some(r.slot),
                slot,
                name: r.player.clone().unwrap_or_else(|| "Empty".into()),
                shirt: None,
                role: r.ip_role.clone(),
                oop_role: r.oop_role.clone(),
                rating: r.stars.clone(),
                flag: None,
                side_order,
            },
        )
    }))
}

fn classify_pitch_slot(raw: &str, idx: usize) -> (usize, u8) {
    const FALLBACK: [(usize, u8); 10] = [
        (0, 2),
        (1, 0),
        (1, 1),
        (1, 3),
        (1, 4),
        (3, 0),
        (3, 2),
        (3, 4),
        (4, 0),
        (4, 2),
    ];
    let fb = || FALLBACK.get(idx).copied().unwrap_or((4, 4));
    let has = |s: &str, k: &str| s.split(' ').any(|x| x == k);
    let primary = raw.split(',').next().unwrap_or("").trim();
    if primary.is_empty()
        || primary
            .trim_start_matches('#')
            .chars()
            .all(|c| c.is_ascii_digit())
    {
        return fb();
    }
    let upper = primary.to_uppercase();
    let (bp, paren) = upper
        .split_once('(')
        .map_or((upper.as_str(), ""), |(a, b)| {
            (a.trim(), b.trim_end_matches(')').trim())
        });
    let base = bp.split('/').next().unwrap_or(bp).trim();
    const LINES: [&str; 5] = [
        "GK GR G POR TW GB",
        "D DL DC DR DE DD DCL DCR DLC DRC CB LCB RCB LB RB DEF ZAG LD LE SW LIB",
        "DM DMC DML DMR CDM MD MDC MDE MDD VOL WB WBL WBR LWB RWB DA DAE DAD AL ALA",
        "M ML MC MR ME MCL MCR CM LCM RCM LM RM WM W WL WR MID",
        "AM AMC AML AMR CAM MO MOC MOE MOD LW RW PL PLC PLE PLD ST STC STL STR CF SS FW FWD ATT AT AV ATA F9",
    ];
    let Some(line) = LINES.iter().position(|l| has(l, base)) else {
        return fb();
    };
    let side = if !paren.is_empty() {
        match paren {
            "L" | "E" => 0,
            "LC" | "CL" | "EC" | "CE" => 1,
            "C" => 2,
            "RC" | "CR" | "DC" | "CD" => 3,
            "R" | "D" => 4,
            _ if paren.contains('L') || paren.contains('E') => 0,
            _ if paren.contains('R') || paren.contains('D') => 4,
            _ => 2,
        }
    } else if has(
        "DL DE LB LE WBL LWB DAE DML MDE ML ME LM WL AML MOE LW STL PLE",
        base,
    ) {
        0
    } else if has("DCL DLC LCB MCL LCM", base) {
        1
    } else if has("DCR DRC RCB MCR RCM", base) {
        3
    } else if has(
        "DR DD RB LD WBR RWB DAD DMR MDD MR RM WR AMR MOD RW STR PLD",
        base,
    ) {
        4
    } else {
        2
    };
    (line, side)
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
            &json!({"out_of_possession": [{"index": 0, "value": "Bloco Médio", "editable": false}]}),
        );
        assert_eq!(boards.team_instructions.in_possession.len(), 2);
        assert_eq!(
            boards.team_instructions.out_of_possession[0].value,
            "Bloco Médio"
        );
        assert!(!boards.team_instructions.out_of_possession[0].editable);

        boards.ingest(
            "game_opposition_instructions_read",
            &json!({
                "advisor": "Assistant Manager",
                "advice": "Press their playmaker tightly.",
                "advice_counter": "1/3",
                "count": 1,
                "players": [{"player": "Gyokeres", "position": "PL (C)", "rating": "7.8", "editable": true}]
            }),
        );
        let opp_ins = boards.opposition_instructions.as_ref().unwrap();
        assert_eq!(opp_ins.advisor.as_deref(), Some("Assistant Manager"));
        assert_eq!(opp_ins.players.len(), 1);
        assert_eq!(opp_ins.players[0].player, "Gyokeres");

        boards.ingest(
            "game_set_piece_routine",
            &json!({
                "note": null, "side": "left",
                "preview": {"set_piece_type": "Cantos", "scenario": "attacking", "side": "left"},
                "routines": ["1", "2"], "current_routine": "1",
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

        boards.ingest(
            "game_set_piece_priorities",
            &json!({
                "changed": false, "set_piece_type": "Cantos", "scenario": "attacking",
                "lists": {
                    "category": "Aerial Threats", "categories": ["Aerial Threats", "Creators"],
                    "ranking": [{"rank": 1, "player": "Antonio Silva", "number": "4", "status": "XI", "ratings": {"Impulsão": "16"}}],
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

        boards.ingest(
            "game_set_piece_takers_manage",
            &json!({
                "changed": false, "set_piece_type": "Cantos",
                "left_foot": [{"rank": "1", "player": "Di Maria"}],
                "right_foot": [{"rank": "1", "player": "Kokcu"}]
            }),
        );
        let takers = boards.set_pieces.takers.as_ref().unwrap();
        assert_eq!(takers.left_foot[0].player, "Di Maria");
        assert_eq!(takers.right_foot[0].player, "Kokcu");

        boards.ingest(
            "game_penalties_manage",
            &json!({"changed": false, "takers": [{"rank": "1", "player": "Di Maria"}, {"rank": "2", "player": "Pavlidis"}]}),
        );
        assert_eq!(boards.set_pieces.penalty_takers.len(), 2);
        assert_eq!(boards.set_pieces.penalty_takers[1].player, "Pavlidis");

        boards.ingest(
            "game_data_hub_read",
            &json!({
                "tab": "Conclusões Importantes", "tabs": ["Conclusões Importantes", "Último Jogo"],
                "summary": "Strong pressing output.",
                "radars": [{"title": "DESEMPENHO GLOBAL", "scope": "Liga", "verdict": "Acima da média", "stats": {"% Passe": "86,5"}}],
                "highlights": [{"title": "Ataque", "verdict": "Excelente", "comment": "Criam muitas ocasiões."}]
            }),
        );
        let hub = boards.data_hub.as_ref().unwrap();
        assert_eq!(hub.summary.as_deref(), Some("Strong pressing output."));
        assert_eq!(hub.radars.len(), 1);
        assert_eq!(hub.highlights[0].title, "Ataque");

        boards.ingest(
            "game_opposition_report_read",
            &json!({
                "tab": "Visão Geral", "tabs": ["Visão Geral", "Formação"],
                "next_match": {"opponent": "San Jose", "standing": "15º na MLS", "competition": "MLS", "venue": "Casa", "date": "7 Nov 2026", "time": "18:00"},
                "manager": {"name": "Steve Ralston", "preferred_formation": "4-2-3-1"},
                "notable_players": [{"player": "Timo Werner", "position": "PL (C)", "stat": "Mais Golos", "value": "14"}],
                "news": ["Eduard Lowen inelegivel"], "summary": "Um jogo disputado.", "radars": []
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

        boards.ingest(
            "game_transfer_activity_read",
            &json!({
                "activity_tab": "Actividade (2)", "transfer_budget": "25M €", "wage_budget": "1,4M €/m",
                "empty": false, "entries": ["Player A", "Player B"], "selected_player": "Player A",
                "offers": [{"club": "FC Porto", "kind": "Transferência", "terms": ["12M €", "15% revenda"], "status": "Pendente", "amount": "12M €"}]
            }),
        );
        let act = boards.transfers.activity.as_ref().unwrap();
        assert_eq!(act.transfer_budget.as_deref(), Some("25M €"));
        assert_eq!(act.entries.len(), 2);
        assert_eq!(act.offers[0].club.as_deref(), Some("FC Porto"));
        assert_eq!(act.offers[0].terms.len(), 2);

        boards.ingest(
            "game_transfer_clauses_read",
            &json!({
                "tab": "all", "balance": "40M €", "available_budget": "20M €", "spent_this_season": "10M €",
                "count": 1, "clauses": [{"player": "Joao Neves", "clause": "20% revenda"}],
                "selected": {"player": "Joao Neves", "club": "PSG", "items": [{"title": "Percentagem da próxima venda", "amount": "20%", "description": "20% do lucro"}]}
            }),
        );
        let clauses = boards.transfers.clauses.as_ref().unwrap();
        assert_eq!(clauses.clauses[0].player, "Joao Neves");
        assert_eq!(
            clauses.selected.as_ref().unwrap().club.as_deref(),
            Some("PSG")
        );

        boards.ingest(
            "game_transfer_history_read",
            &json!({
                "season": "2026/27", "in_count": 1,
                "in": [{"date": "1 Jul 2026", "player": "Pavlidis", "club": "AZ", "fee": "18M €"}],
                "out_count": 1,
                "out": [{"date": "5 Jul 2026", "player": "Rafa", "club": "Besiktas", "fee": "Livre"}]
            }),
        );
        let hist = boards.transfers.history.as_ref().unwrap();
        assert_eq!(hist.season.as_deref(), Some("2026/27"));
        assert_eq!(hist.incoming[0].player, "Pavlidis");
        assert_eq!(hist.outgoing[0].fee.as_deref(), Some("Livre"));

        boards.ingest("game_scouting_read", &json!({"section": "focuses", "header": "Focos de Recrutamento", "count": 1, "focuses": [{"name": "América do Sul", "results": "22 resultados", "count": 22}]}));
        assert_eq!(boards.scouting.focuses[0].count, Some(22));
        boards.ingest("game_scouting_read", &json!({"section": "assignments", "summary": "6 observadores activos", "scouts_count": 1, "scouts": [{"name": "Pedro Ferreira", "role": "Observador Chefe"}]}));
        assert_eq!(boards.scouting.scouts[0].name, "Pedro Ferreira");
        boards.ingest("game_scouting_read", &json!({"section": "range", "budget_remaining": "800m €", "selected": 1, "packages": [{"index": 0, "name": "Europa", "cost": "250m €", "description": "Ligação europeia", "selected": false}, {"index": 1, "name": "Mundo", "cost": "600m €", "description": "Cobertura global", "selected": true}]}));
        assert_eq!(boards.scouting.range_selected, Some(1));
        assert!(boards.scouting.range_packages[1].selected);
        boards.ingest("game_scouting_read", &json!({"section": "priorities", "scout": "Todos", "count": 1, "players": [{"player": "Wonderkid", "rank": "1º", "grade": "A+"}]}));
        assert_eq!(boards.scouting.priorities[0].player, "Wonderkid");
        assert_eq!(boards.scouting.priorities[0].grade.as_deref(), Some("A+"));

        boards.ingest(
            "game_training_intensity_read",
            &json!({"count": 2, "bands": [
                {"index": 0, "condition": "Muito Baixa", "intensity": "Sem Trabalho de Campo", "enabled": true},
                {"index": 4, "condition": "Excelente", "intensity": "Intensidade Dupla", "enabled": true}
            ]}),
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
        assert_eq!(lines[0].len(), 1);
        assert_eq!(lines[0][0].name, "Trubin");
        assert_eq!(lines[1].len(), 4);
        assert_eq!(lines[1][0].name, "Carreras");
        assert_eq!(lines[1][3].name, "Bah");
        assert_eq!(lines[2].len(), 2);
        assert_eq!(lines[3].len(), 0);
        assert_eq!(lines[4].len(), 4);
        assert_eq!(lines[4][0].name, "Aktürkoglu");
        assert_eq!(lines[4][3].name, "Di Maria");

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
