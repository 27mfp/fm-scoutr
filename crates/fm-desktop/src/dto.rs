//! CamelCase serde DTOs for the Tauri v2 IPC command contract.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// App & Saves
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub preferences: PreferencesDto,
    pub saves: Vec<SaveEntryDto>,
    pub careers: Vec<CareerGroupDto>,
    pub snapshots: Vec<SnapshotDto>,
    pub graphics_summary: GraphicsSummaryDto,
    pub catalog_path: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CareerGroupDto {
    pub name: String,
    pub saves: Vec<SaveEntryDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveEntryDto {
    pub path: String,
    pub name: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub modified_ms: Option<u64>,
    pub last_saved_label: String,
    pub game: Option<String>,
    pub build: Option<String>,
    pub known_build: bool,
    pub game_date: Option<String>,
    pub error: Option<String>,
    pub read_ms: f64,
    pub snapshot_id: Option<i64>,
    pub written_since_import: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotDto {
    pub id: i64,
    pub source: String,
    pub save_name: String,
    pub game: String,
    pub build: String,
    pub game_date: Option<String>,
    pub size_bytes: i64,
    pub imported_at: String,
}

impl From<fm_store::Snapshot> for SnapshotDto {
    fn from(s: fm_store::Snapshot) -> Self {
        Self {
            id: s.id,
            source: s.source,
            save_name: s.save_name,
            game: s.game,
            build: s.build,
            game_date: s.game_date,
            size_bytes: s.size_bytes,
            imported_at: s.imported_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgressEvent {
    pub save_path: String,
    pub table: String,
    pub completed: usize,
    pub total: usize,
    pub done: bool,
    pub error: Option<String>,
    pub snapshot_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupDto {
    pub path: String,
    pub file_name: String,
    pub save_name: String,
    pub created_at: String,
    pub size_bytes: u64,
    pub game_date: Option<String>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PruneResultDto {
    pub deleted_count: usize,
    pub deleted_ids: Vec<i64>,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub ms: f64,
}

// ---------------------------------------------------------------------------
// Home Dashboard & Fixtures
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixtureDto {
    pub fixture_uid: Option<i64>,
    pub opponent_uid: Option<i64>,
    #[serde(default)]
    pub opponent_unique_id: Option<i64>,
    pub competition_id: Option<i64>,
    pub date: String,
    pub competition: String,
    pub opponent: String,
    pub venue: String,
    pub played: bool,
    pub score: Option<String>,
    pub result_tag: Option<String>,
    pub goals_for: Option<i64>,
    pub goals_against: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardFinancesDto {
    pub month: Option<String>,
    pub balance: Option<i64>,
    pub income: Option<i64>,
    pub expenditure: Option<i64>,
    #[serde(default)]
    pub transfer_budget: Option<i64>,
    #[serde(default)]
    pub wage_budget: Option<i64>,
    pub balance_formatted: Option<String>,
    pub income_formatted: Option<String>,
    pub expenditure_formatted: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InjuredPlayerDto {
    #[serde(default)]
    pub player_uid: u64,
    #[serde(default)]
    pub unique_id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub position: String,
    pub detail: String,
    #[serde(default)]
    pub return_estimate: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContractAlertDto {
    pub player_uid: u64,
    #[serde(default)]
    pub unique_id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub position: String,
    #[serde(default)]
    pub age: Option<u32>,
    pub contract_end: String,
    #[serde(default)]
    pub wage: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadHealthDto {
    pub first_team: usize,
    pub total: usize,
    pub avg_age: Option<f64>,
    pub avg_ca: Option<f64>,
    pub expiring6m: usize,
    pub injured_count: usize,
    pub suspended: usize,
    pub loaned_in: usize,
    pub loaned_out: usize,
    pub injured_players: Vec<InjuredPlayerDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSignalDto {
    pub severity: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardDto {
    pub club_name: Option<String>,
    pub club_uid: Option<u32>,
    #[serde(default)]
    pub club_unique_id: Option<i64>,
    #[serde(default)]
    pub manager_name: Option<String>,
    pub in_game_date: Option<String>,
    pub next_match: Option<FixtureDto>,
    pub recent_results: Vec<FixtureDto>,
    pub finances: DashboardFinancesDto,
    #[serde(default)]
    pub wage_spend: Option<i64>,
    #[serde(default)]
    pub expiring_contracts: Vec<ContractAlertDto>,
    #[serde(default)]
    pub shortlist_count: usize,
    #[serde(default)]
    pub league_position: Option<i64>,
    #[serde(default)]
    pub league_name: Option<String>,
    #[serde(default)]
    pub points: Option<i64>,
    #[serde(default)]
    pub played: Option<i64>,
    #[serde(default)]
    pub goal_difference: Option<i64>,
    pub squad_health: SquadHealthDto,
    pub signals: Vec<DashboardSignalDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixturesDto {
    pub club_name: Option<String>,
    pub club_uid: Option<u32>,
    #[serde(default)]
    pub club_unique_id: Option<i64>,
    pub in_game_date: Option<String>,
    pub upcoming: Vec<FixtureDto>,
    pub played: Vec<FixtureDto>,
}

// ---------------------------------------------------------------------------
// Players, Profiles, Filters & Edits
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayersQueryReq {
    pub save_id: i64,
    pub search: String,
    pub club: String,
    pub position: String,
    pub nationality: String,
    pub min_ca: Option<i64>,
    pub max_ca: Option<i64>,
    pub min_pa: Option<i64>,
    pub max_pa: Option<i64>,
    pub min_age: Option<i64>,
    pub max_age: Option<i64>,
    pub max_wage: Option<i64>,
    pub max_value: Option<i64>,
    pub expiring_months: Option<u32>,
    pub free_agents_only: bool,
    pub wonderkids_only: bool,
    pub my_club_only: bool,
    pub shortlist_only: bool,
    pub same_gender_only: bool,
    pub min_role_score: Option<f64>,
    pub role_code: Option<String>,
    pub sort_by: Option<String>,
    pub sort_dir: Option<String>,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSummaryDto {
    pub ordinal: i64,
    pub uid: i64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub club_uid: Option<i64>,
    pub club: Option<String>,
    pub club_gender: Option<i64>,
    pub nation_id: Option<i64>,
    pub nation: Option<String>,
    pub age: Option<i64>,
    pub current_ability: i64,
    pub potential_ability: Option<i64>,
    pub wage: Option<i64>,
    pub contract_end: Option<String>,
    pub transfer_value: Option<i64>,
    pub estimated_value_min: Option<i64>,
    pub estimated_value_max: Option<i64>,
    pub position: String,
    pub positions: Vec<String>,
    pub shortlisted: bool,
    pub has_note: bool,
    pub role_score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayersQueryRes {
    pub total: usize,
    pub filtered: usize,
    pub rows: Vec<PlayerSummaryDto>,
    pub managed_club_uid: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttributeItemDto {
    pub key: String,
    pub label: String,
    pub value: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttributeGroupDto {
    pub label: String,
    pub items: Vec<AttributeItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleRatingDto {
    pub role_code: String,
    pub role_name: String,
    pub best_position: String,
    pub score: f64,
    pub attribute_score: f64,
    pub position_familiarity: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarScoresDto {
    pub attacking: f64,
    pub technical: f64,
    pub mental: f64,
    pub physical: f64,
    pub defending: f64,
    pub speed: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyValueDto {
    pub label: String,
    pub value: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionFamiliarityDto {
    pub position: String,
    pub rating: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerProfileDto {
    pub save_id: i64,
    pub ordinal: i64,
    pub uid: i64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub club_uid: Option<i64>,
    pub club: Option<String>,
    pub nation: Option<String>,
    pub age: Option<i64>,
    pub current_ability: Option<i64>,
    pub potential_ability: Option<i64>,
    pub potential_range: Option<String>,
    pub positions: Vec<String>,
    pub position_familiarity: Vec<PositionFamiliarityDto>,
    pub attribute_groups: Vec<AttributeGroupDto>,
    pub role_ratings: Vec<RoleRatingDto>,
    pub radar_scores: RadarScoresDto,
    pub info: Vec<KeyValueDto>,
    pub contract: Vec<KeyValueDto>,
    pub traits: Vec<String>,
    pub unmapped_traits: usize,
    pub hidden: Vec<AttributeItemDto>,
    pub note: String,
    pub shortlisted: bool,
    pub condition: Option<u8>,
    pub sharpness: Option<u8>,
    pub reputation: Vec<KeyValueDto>,
    pub raw_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonHistoryDto {
    pub season: Option<i64>,
    pub club: Option<String>,
    pub kind: String,
    pub appearances: Option<i64>,
    pub goals: Option<i64>,
    pub assists: Option<i64>,
    pub rating: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressionPointDto {
    pub save_id: i64,
    pub game_date: Option<String>,
    pub imported_at: String,
    pub age: Option<i64>,
    pub club: Option<String>,
    pub current_ability: Option<i64>,
    pub potential_ability: Option<i64>,
    pub transfer_value: Option<i64>,
    pub wage: Option<i64>,
    pub attributes: BTreeMap<String, u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldEditDto {
    pub field: String,
    pub value: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditOutcomeDto {
    pub output_path: String,
    pub journal_path: Option<String>,
    pub edits: usize,
    pub players: usize,
    pub ms: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedFilterDto {
    pub name: String,
    pub search: String,
    pub club: String,
    pub position: String,
    pub min_ca: String,
    pub max_ca: String,
    pub min_pa: String,
    pub max_pa: String,
    pub min_age: String,
    pub max_age: String,
    pub max_wage: String,
    pub contract_before: String,
    pub max_value: String,
    pub min_familiarity: String,
    pub my_club_only: bool,
    pub shortlist_only: bool,
}

// ---------------------------------------------------------------------------
// Clubs & Staff Catalog
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRowDto {
    pub ordinal: i64,
    pub uid: i64,
    pub unique_id: Option<i64>,
    pub club_uid: Option<i64>,
    pub cells: Vec<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogQueryRes {
    pub total: usize,
    pub filtered: usize,
    pub headers: Vec<String>,
    pub rows: Vec<CatalogRowDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileGroupDto {
    pub title: String,
    pub fields: Vec<KeyValueDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClubSummaryDto {
    pub name: String,
    pub short_name: Option<String>,
    pub nation: Option<String>,
    pub reputation: Option<i64>,
    pub gender: Option<String>,
    pub latest_balance: Option<String>,
    pub transfer_budget: Option<String>,
    pub wage_budget: Option<String>,
    pub stadium_name: Option<String>,
    pub stadium_capacity: Option<String>,
    pub staff_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClubStaffItemDto {
    pub uid: Option<i64>,
    pub unique_id: Option<i64>,
    pub name: String,
    pub job: String,
    pub age: Option<i64>,
    pub ca: Option<i64>,
    pub pa: Option<i64>,
    pub wage: Option<String>,
    pub contract_end: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClubProfileDto {
    pub save_id: i64,
    pub uid: i64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub summary: ClubSummaryDto,
    pub staff_roster: Vec<ClubStaffItemDto>,
    pub groups: Vec<ProfileGroupDto>,
    pub note: String,
    pub raw_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StaffProfileDto {
    pub save_id: i64,
    pub ordinal: i64,
    pub uid: i64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub job: Option<String>,
    pub club_name: Option<String>,
    pub club_uid: Option<i64>,
    pub nation: Option<String>,
    pub wage: Option<String>,
    pub contract_end: Option<String>,
    pub ca: Option<i64>,
    pub pa: Option<i64>,
    pub age: Option<i64>,
    pub groups: Vec<ProfileGroupDto>,
    pub raw_json: String,
}

// ---------------------------------------------------------------------------
// Squad & Tactics
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadPlayerDto {
    pub uid: u64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub age: Option<i64>,
    pub position: String,
    pub positions: Vec<String>,
    pub ca: i64,
    pub pa: Option<i64>,
    pub value: Option<i64>,
    pub wage: Option<i64>,
    pub contract_end: Option<String>,
    pub team_slot: Option<u32>,
    pub on_loan: bool,
    pub suspended: bool,
    pub injured: bool,
    pub condition: Option<u8>,
    pub sharpness: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadOverviewDto {
    pub total: usize,
    pub first_team: usize,
    pub youth_and_reserves: usize,
    pub avg_age: Option<f64>,
    pub avg_ca: Option<f64>,
    pub avg_pa: Option<f64>,
    pub gk: usize,
    pub def: usize,
    pub mid: usize,
    pub fwd: usize,
    pub expiring_soon: usize,
    pub loaned_in: usize,
    pub suspended: usize,
    pub injured: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepthChartPlayerDto {
    pub uid: u64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub age: Option<i64>,
    pub ca: i64,
    pub pa: Option<i64>,
    pub position: String,
    pub injured: bool,
    pub tier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepthChartLineDto {
    pub position: String,
    pub starters: Vec<DepthChartPlayerDto>,
    pub backups: Vec<DepthChartPlayerDto>,
    pub youth: Vec<DepthChartPlayerDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadDto {
    pub club_name: String,
    pub club_uid: u32,
    #[serde(default)]
    pub club_unique_id: Option<i64>,
    #[serde(default)]
    pub formation: Option<String>,
    pub in_game_date: Option<String>,
    pub rows: Vec<SquadPlayerDto>,
    pub overview: SquadOverviewDto,
    pub depth_chart: Vec<DepthChartLineDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BestXiStarterDto {
    pub slot_label: String,
    pub role_code: String,
    pub role_name: String,
    pub pitch_row: u8,
    pub pitch_col: u8,
    pub player_uid: u64,
    pub unique_id: Option<i64>,
    pub player_name: String,
    pub score: f64,
    pub age: Option<u32>,
    pub ca: Option<u32>,
    pub injured: bool,
    pub natural_position: String,
    pub position_familiarity: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BestXiBenchDto {
    pub player_uid: u64,
    pub unique_id: Option<i64>,
    pub player_name: String,
    pub age: Option<u32>,
    pub ca: Option<u32>,
    pub natural_position: String,
    pub best_role_code: String,
    pub best_role_name: String,
    pub best_score: f64,
    pub injured: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BestXiDto {
    pub formation: String,
    pub average_rating: f64,
    pub considered_players: usize,
    pub starters: Vec<BestXiStarterDto>,
    pub bench: Vec<BestXiBenchDto>,
    pub available_formations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomFieldOpDto {
    pub field: String,
    pub op: String,
    pub value: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkPresetDto {
    pub name: String,
    pub builtin: bool,
    pub fields: Vec<CustomFieldOpDto>,
}

// ---------------------------------------------------------------------------
// Compare & Tables
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDiffDto {
    pub table: String,
    pub label: String,
    pub key: Vec<String>,
    pub old_imported: bool,
    pub new_imported: bool,
    pub comparable: bool,
    pub old_rows: i64,
    pub new_rows: i64,
    pub unchanged: i64,
    pub added: i64,
    pub removed: i64,
    pub keys_added: i64,
    pub keys_removed: i64,
    pub keys_changed: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotDiffDto {
    pub old: SnapshotDto,
    pub new: SnapshotDto,
    pub tables: Vec<TableDiffDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldChangeDto {
    pub path: String,
    pub old: String,
    pub new: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowDiffDto {
    pub key: Vec<String>,
    pub name: Option<String>,
    pub change: String,
    pub fields: Vec<FieldChangeDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditJournalDto {
    pub path: String,
    pub file_name: String,
    pub save_name: String,
    pub modified_ms: u64,
    pub edits: usize,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoOutcomeDto {
    pub output_path: String,
    pub restored_fields: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableMetaDto {
    pub name: String,
    pub label: String,
    pub carries_season: bool,
    #[serde(default)]
    pub row_count: i64,
    #[serde(default)]
    pub compressed_bytes: u64,
    #[serde(default)]
    pub columns: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TablePageDto {
    pub table: String,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub columns: Vec<String>,
    pub rows: Vec<Value>,
    pub summary: String,
}

// ---------------------------------------------------------------------------
// Live Game Manage
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManageParamSpecDto {
    pub name: String,
    pub description: String,
    pub required: bool,
    pub kind: String,
    pub enum_values: Vec<String>,
    pub minimum: Option<i64>,
    pub maximum: Option<i64>,
    pub default_value: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManageActionSpecDto {
    pub name: String,
    pub title: String,
    pub description: String,
    pub domain: String,
    pub domain_label: String,
    pub backend: String,
    pub read_only: bool,
    pub destructive: bool,
    pub has_expect_guard: bool,
    pub requires_apply: bool,
    pub params: Vec<ManageParamSpecDto>,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveStatusDto {
    pub connected: bool,
    pub addr: String,
    pub error: Option<String>,
    pub flow_state: Option<String>,
    pub is_live_match: bool,
    pub match_screen: Option<String>,
    pub in_game_date: Option<String>,
    pub club_name: Option<String>,
    pub incoming_offer: Option<String>,
    pub blockers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionErrorDto {
    pub code: String,
    pub message: String,
    pub next_step: String,
    pub retryable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionRunDto {
    pub action: String,
    pub title: String,
    pub applied: bool,
    pub ms: f64,
    pub ok: bool,
    pub data: Option<Value>,
    pub error: Option<ActionErrorDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorCheckDto {
    pub name: String,
    pub status: String,
    pub detail: String,
    pub next_step: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStepDto {
    pub what: String,
    pub done: bool,
}

// ---------------------------------------------------------------------------
// Settings & Graphics
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatPreferencesDto {
    pub agent: String,
    pub custom_command: String,
    pub open: bool,
    pub width: f32,
    pub proposals: bool,
    pub claude_login: String,
    pub pi_local: bool,
    pub choices: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreferencesDto {
    pub date_style: String,
    pub time_style: String,
    pub zone: String,
    pub seconds: bool,
    pub import_time: String,
    pub auto_import: bool,
    pub currency_code: String,
    pub money_scale: f64,
    pub wage_period: String,
    pub theme: String,
    pub ui_scale: f64,
    pub bridge_addr: String,
    pub fog_of_war: bool,
    pub language: String,
    pub auto_poll_live: bool,
    pub player_columns: Vec<String>,
    pub chat: ChatPreferencesDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphicsSummaryDto {
    pub summary: String,
    pub faces: usize,
    pub club_logos: usize,
    pub competition_logos: usize,
    pub flags: usize,
    pub roots: Vec<String>,
    pub configured_folder: Option<String>,
}

// ---------------------------------------------------------------------------
// Chat / OpenCode Agent
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfoDto {
    pub id: String,
    pub label: String,
    pub installed: bool,
    pub login_hint: String,
    pub fenced: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatContextDto {
    pub save_path: Option<String>,
    pub career: Option<String>,
    pub managed_club: Option<String>,
    pub in_game_date: Option<String>,
    pub view: Option<String>,
    pub selection: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatOptionChoiceDto {
    pub id: String,
    pub label: String,
    pub group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatConfigOptionDto {
    pub id: String,
    pub label: String,
    pub category: String,
    pub current_value: String,
    pub options: Vec<ChatOptionChoiceDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatUsageDto {
    pub used: u64,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatStateDto {
    pub status: String,
    pub agent_id: String,
    pub conversation_id: Option<i64>,
    pub career: Option<String>,
    pub title: Option<String>,
    pub entries: Vec<Value>,
    pub config_options: Vec<ChatConfigOptionDto>,
    pub usage: Option<ChatUsageDto>,
    pub login_hint: Option<String>,
    pub error: Option<String>,
    pub resumed: bool,
    pub auth_methods: Vec<ChatAuthMethodDto>,
    pub available_commands: Vec<ChatCommandDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummaryDto {
    pub id: i64,
    pub career: String,
    pub agent: String,
    pub title: String,
    pub updated_at: String,
    pub created_at: String,
    #[serde(default)]
    pub message_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEventEnvelope {
    pub kind: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerEditFieldDto {
    pub key: String,
    pub label: String,
    pub group: String,
    pub kind: String,
    pub original: u32,
    pub min: u32,
    pub max: u32,
    pub step: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritableFieldSpecDto {
    pub key: String,
    pub label: String,
    pub group: String,
    pub min: u32,
    pub max: u32,
    pub step: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixtureMatchStatDto {
    pub player_uid: Option<i64>,
    pub player_name: String,
    pub position: Option<String>,
    pub minutes: Option<u32>,
    pub goals: Option<u32>,
    pub assists: Option<u32>,
    pub rating: Option<f64>,
    pub passes_completed: Option<u32>,
    pub passes_attempted: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompetitionStandingRowDto {
    pub position: i64,
    pub club_uid: Option<i64>,
    pub club_unique_id: Option<i64>,
    pub club_name: String,
    pub is_managed: bool,
    pub played: i64,
    pub won: i64,
    pub drawn: i64,
    pub lost: i64,
    pub goals_for: i64,
    pub goals_against: i64,
    pub goal_difference: i64,
    pub points: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompetitionTableDto {
    pub competition_id: Option<u64>,
    pub competition_name: String,
    pub club_count: usize,
    pub contains_managed: bool,
    pub rows: Vec<CompetitionStandingRowDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompetitionLeaderDto {
    pub player_uid: i64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub club: String,
    pub position: String,
    pub appearances: i64,
    pub minutes: i64,
    pub goals: i64,
    pub assists: i64,
    pub avg_rating: Option<f64>,
    pub xg: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompetitionsOverviewDto {
    pub managed_club_uid: Option<u32>,
    pub managed_club_name: Option<String>,
    pub tables: Vec<CompetitionTableDto>,
    pub top_scorers: Vec<CompetitionLeaderDto>,
    pub top_assists: Vec<CompetitionLeaderDto>,
    pub top_rated: Vec<CompetitionLeaderDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAuthMethodDto {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCommandDto {
    pub name: String,
    pub description: String,
    pub source: String,
}
