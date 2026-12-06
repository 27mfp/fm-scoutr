//! Window-free state and data parsers for the Manager Home Dashboard (`DashboardView`).
//!
//! Aggregates offline save tables (`players`, `fixtures`, `finances`, `injuries`) into a compact
//! [`DashboardData`] summary without touching `gpui` or a window.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{Months, NaiveDate};
use serde_json::Value;

use super::fixtures_view::{FixtureRow, parse_club_fixtures_with_competitions};

/// Aggregated snapshot shown on the Manager Home Dashboard.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DashboardData {
    pub club_name: Option<String>,
    pub club_uid: Option<u32>,
    pub in_game_date: Option<String>,
    pub next_match: Option<FixtureRow>,
    pub recent_results: Vec<FixtureRow>,
    pub squad_first_team: usize,
    pub squad_total: usize,
    pub avg_age: Option<f64>,
    pub avg_ca: Option<f64>,
    pub expiring_6m: usize,
    pub injured_count: usize,
    pub injured_players: Vec<(String, String)>,
    pub loaned_in: usize,
    pub loaned_out: usize,
    pub suspended: usize,
    pub latest_balance: Option<i64>,
    pub latest_income: Option<i64>,
    pub latest_expenditure: Option<i64>,
    pub latest_finance_month: Option<String>,
}

/// Extract `(latest_finance_month, latest_balance, latest_income, latest_expenditure)` for
/// `club_uid` from `fm_core`'s `finances` JSON lines.
///
/// Exact keys from `crates/fm-core/src/tables/finances.rs`: `club_uid`, `month`, `balance`,
/// `total_income`, `total_expenditure`.
pub fn parse_finances_latest(
    finance_jsons: &[String],
    club_uid: u32,
) -> (Option<String>, Option<i64>, Option<i64>, Option<i64>) {
    let target = u64::from(club_uid);
    let mut best_month: Option<String> = None;
    let mut best_values: Option<(Option<i64>, Option<i64>, Option<i64>)> = None;

    for raw in finance_jsons {
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        if value.get("club_uid").and_then(Value::as_u64) != Some(target) {
            continue;
        }
        let month = value
            .get("month")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let is_newer = match (&best_month, &month) {
            (None, _) => true,
            (Some(prev), Some(curr)) => curr.as_str() >= prev.as_str(),
            (Some(_), None) => false,
        };
        if is_newer {
            best_month = month;
            best_values = Some((
                value.get("balance").and_then(Value::as_i64),
                value.get("total_income").and_then(Value::as_i64),
                value.get("total_expenditure").and_then(Value::as_i64),
            ));
        }
    }

    match best_values {
        Some((balance, income, expenditure)) => (best_month, balance, income, expenditure),
        None => (None, None, None, None),
    }
}

/// Extract current club injuries as `(player_name, injury_detail)` pairs from `fm_core`'s
/// `injuries` JSON lines.
///
/// Exact keys from `crates/fm-core/src/tables/injuries/mod.rs`: `kind` (`"typed"` for active
/// typed injuries vs `"history"` for historical injury log entries), `player_uid`, `player_name`,
/// `date`, `type_id`, `type_name`. Historical log rows (`kind == "history"`) are excluded.
pub fn parse_club_injuries(
    injury_jsons: &[String],
    squad_uids: &HashSet<u64>,
    player_names: &HashMap<u64, String>,
) -> Vec<(String, String)> {
    // Keep one entry per injured squad player, preferring the latest dated entry if duplicates occur.
    let mut by_player: HashMap<u64, (String, String, String)> = HashMap::new();

    for raw in injury_jsons {
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let kind = value.get("kind").and_then(Value::as_str);
        if kind == Some("history") {
            continue;
        }
        let Some(uid) = value.get("player_uid").and_then(Value::as_u64) else {
            continue;
        };
        if !squad_uids.contains(&uid) {
            continue;
        }

        let name = player_names
            .get(&uid)
            .cloned()
            .or_else(|| {
                value
                    .get("player_name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| format!("Player #{uid}"));

        let label = value
            .get("type_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                value
                    .get("type_id")
                    .and_then(Value::as_u64)
                    .map(|id| format!("Injury #{id}"))
            })
            .unwrap_or_else(|| String::from("Injured"));

        let date = value
            .get("date")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_default()
            .to_owned();

        let detail = if date.is_empty() {
            label
        } else {
            format!("{label} · since {date}")
        };

        let replace = match by_player.get(&uid) {
            None => true,
            Some((_, _, existing_date)) => date.as_str() >= existing_date.as_str(),
        };
        if replace {
            by_player.insert(uid, (name, detail, date));
        }
    }

    let mut entries: Vec<(String, String, String)> = by_player.into_values().collect();
    // Earliest onset date first (undated last), then player name ascending.
    entries.sort_by(|a, b| {
        a.2.is_empty()
            .cmp(&b.2.is_empty())
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.0.cmp(&b.0))
    });

    entries
        .into_iter()
        .map(|(name, detail, _)| (name, detail))
        .collect()
}

/// Assemble a complete [`DashboardData`] snapshot from raw decoded save table rows.
#[allow(clippy::too_many_arguments)]
pub fn build_dashboard_data(
    club_uid: Option<u32>,
    club_name: Option<String>,
    in_game_date: Option<String>,
    squad_jsons: &[String],
    fixture_jsons: &[String],
    finance_jsons: &[String],
    injury_jsons: &[String],
    loaned_out: usize,
) -> DashboardData {
    build_dashboard_data_with_competitions(
        club_uid,
        club_name,
        in_game_date,
        squad_jsons,
        fixture_jsons,
        finance_jsons,
        injury_jsons,
        loaned_out,
        &HashMap::new(),
    )
}

/// Same as [`build_dashboard_data`], resolving fixture competition labels from
/// `competition_names` when available.
#[allow(clippy::too_many_arguments)]
pub fn build_dashboard_data_with_competitions(
    club_uid: Option<u32>,
    club_name: Option<String>,
    in_game_date: Option<String>,
    squad_jsons: &[String],
    fixture_jsons: &[String],
    finance_jsons: &[String],
    injury_jsons: &[String],
    loaned_out: usize,
    competition_names: &HashMap<u64, String>,
) -> DashboardData {
    let parsed_players: Vec<Value> = squad_jsons
        .iter()
        .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
        .filter(Value::is_object)
        .collect();

    let squad_total = parsed_players.len();
    let is_first_team = |v: &Value| v.get("team_slot").and_then(Value::as_u64) == Some(0);
    let squad_first_team = parsed_players.iter().filter(|v| is_first_team(v)).count();
    let has_first_team = squad_first_team > 0;

    let today = in_game_date
        .as_deref()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let deadline = today.and_then(|d| d.checked_add_months(Months::new(6)));

    let mut squad_uids = HashSet::with_capacity(squad_total);
    let mut player_names = HashMap::with_capacity(squad_total);
    let mut ages = Vec::new();
    let mut cas = Vec::new();
    let mut expiring_6m = 0usize;
    let mut loaned_in = 0usize;
    let mut suspended = 0usize;

    for player in &parsed_players {
        if let Some(uid) = player.get("uid").and_then(Value::as_u64) {
            squad_uids.insert(uid);
            if let Some(name) = player
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                player_names.insert(uid, name.to_owned());
            }
        }
        if has_first_team && !is_first_team(player) {
            continue;
        }
        if let Some(age) = player.get("age").and_then(Value::as_u64) {
            ages.push(age as f64);
        }
        if let Some(ca) = player
            .get("ability")
            .and_then(|a| a.get("current"))
            .and_then(Value::as_u64)
        {
            cas.push(ca as f64);
        }
        if player.get("on_loan").and_then(Value::as_bool) == Some(true) {
            loaned_in += 1;
        }
        if player
            .get("suspensions")
            .and_then(Value::as_array)
            .is_some_and(|s| !s.is_empty())
        {
            suspended += 1;
        }
        if let (Some(today), Some(deadline), Some(end_str)) = (
            today,
            deadline,
            player
                .get("contract")
                .and_then(|c| c.get("end"))
                .and_then(Value::as_str),
        ) && let Ok(end) = NaiveDate::parse_from_str(end_str, "%Y-%m-%d")
            && (today..=deadline).contains(&end)
        {
            expiring_6m += 1;
        }
    }

    let avg =
        |vals: &[f64]| (!vals.is_empty()).then(|| vals.iter().sum::<f64>() / vals.len() as f64);

    let (next_match, recent_results) = if let Some(uid) = club_uid {
        let name = club_name.as_deref().unwrap_or("");
        let (upcoming, played) = parse_club_fixtures_with_competitions(
            fixture_jsons,
            uid,
            name,
            in_game_date.as_deref(),
            competition_names,
        );
        (
            upcoming.into_iter().next(),
            played.into_iter().take(5).collect(),
        )
    } else {
        (None, Vec::new())
    };

    let injured_players = parse_club_injuries(injury_jsons, &squad_uids, &player_names);
    let injured_count = injured_players.len();

    let (latest_finance_month, latest_balance, latest_income, latest_expenditure) = match club_uid {
        Some(uid) => parse_finances_latest(finance_jsons, uid),
        None => (None, None, None, None),
    };

    DashboardData {
        club_name,
        club_uid,
        in_game_date,
        next_match,
        recent_results,
        squad_first_team,
        squad_total,
        avg_age: avg(&ages),
        avg_ca: avg(&cas),
        expiring_6m,
        injured_count,
        injured_players,
        loaned_in,
        loaned_out,
        suspended,
        latest_balance,
        latest_income,
        latest_expenditure,
        latest_finance_month,
    }
}

/// Window-free state for the Manager Home Dashboard across renders.
#[derive(Debug, Default)]
pub struct DashboardView {
    pub save: Option<PathBuf>,
    pub reading: bool,
    pub error: Option<String>,
    pub data: Option<DashboardData>,
}

impl DashboardView {
    pub fn new() -> Self {
        Self::default()
    }

    /// True when the dashboard has not started or completed a read for `save`.
    pub fn begin(&mut self, save: &Path) -> bool {
        let held = self.save.as_deref() == Some(save);
        if held && (self.reading || self.data.is_some() || self.error.is_some()) {
            return false;
        }
        self.save = Some(save.to_path_buf());
        self.reading = true;
        self.error = None;
        self.data = None;
        true
    }

    /// Store completed dashboard data for `save` (ignores stale reads for another save).
    pub fn finish(&mut self, save: &Path, data: DashboardData) {
        if self.save.as_deref() != Some(save) {
            return;
        }
        self.reading = false;
        self.error = None;
        self.data = Some(data);
    }

    /// Record a read failure for `save` (ignores stale failures for another save).
    pub fn failed(&mut self, save: &Path, error: String) {
        if self.save.as_deref() != Some(save) {
            return;
        }
        self.reading = false;
        self.error = Some(error);
    }

    /// Clear loaded state so the next [`Self::begin`] re-reads from disk.
    pub fn reset(&mut self) {
        self.save = None;
        self.reading = false;
        self.error = None;
        self.data = None;
    }

    pub fn is_reading(&self) -> bool {
        self.reading
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn data(&self) -> Option<&DashboardData> {
        self.data.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_finances_latest_picks_newest_month_for_club() {
        let rows = vec![
            json!({
                "club_uid": 77,
                "club_name": "Argentinos Juniors",
                "month": "2026-05-01",
                "balance": 2_000_000,
                "total_income": 900_000,
                "total_expenditure": 400_000
            })
            .to_string(),
            json!({
                "club_uid": 77,
                "club_name": "Argentinos Juniors",
                "month": "2026-06-01",
                "balance": -150_000,
                "total_income": 1_255_285,
                "total_expenditure": 1_405_285
            })
            .to_string(),
            json!({
                "club_uid": 999,
                "club_name": "Other Club",
                "month": "2026-09-01",
                "balance": 99_000_000,
                "total_income": 10_000_000,
                "total_expenditure": 1_000_000
            })
            .to_string(),
            "not json".to_owned(),
        ];

        let (month, balance, income, expenditure) = parse_finances_latest(&rows, 77);
        assert_eq!(month.as_deref(), Some("2026-06-01"));
        assert_eq!(balance, Some(-150_000));
        assert_eq!(income, Some(1_255_285));
        assert_eq!(expenditure, Some(1_405_285));

        assert_eq!(parse_finances_latest(&rows, 404), (None, None, None, None));
    }

    #[test]
    fn parse_club_injuries_filters_active_squad_injuries_and_skips_history() {
        let rows = vec![
            // Active typed injury for squad player 10
            json!({
                "kind": "typed",
                "player_uid": 10,
                "player_name": "Row Name",
                "date": "2026-09-20",
                "type_id": 42,
                "type_name": "Pulled Hamstring"
            })
            .to_string(),
            // Active typed injury for squad player 11 (sooner return, name falls back to row)
            json!({
                "kind": "typed",
                "player_uid": 11,
                "player_name": "Diogo",
                "date": "2026-09-05",
                "type_id": 7,
                "type_name": "Sprained Ankle"
            })
            .to_string(),
            // Historical log entry for squad player 12 -> must NOT be counted as active
            json!({
                "kind": "history",
                "player_uid": 12,
                "player_name": "Healthy Veteran",
                "date": "2025-11-01",
                "club_uid": 680,
                "cause": "in_match",
                "severity": "moderate"
            })
            .to_string(),
            // Active typed injury for non-squad player 99 -> ignored
            json!({
                "kind": "typed",
                "player_uid": 99,
                "player_name": "Rival Striker",
                "date": "2026-09-10",
                "type_id": 12,
                "type_name": "Broken Toe"
            })
            .to_string(),
        ];

        let squad_uids: HashSet<u64> = [10, 11, 12].into_iter().collect();
        let mut names = HashMap::new();
        names.insert(10, String::from("Antonio Silva"));

        let injuries = parse_club_injuries(&rows, &squad_uids, &names);
        assert_eq!(
            injuries,
            vec![
                (
                    String::from("Diogo"),
                    String::from("Sprained Ankle · since 2026-09-05")
                ),
                (
                    String::from("Antonio Silva"),
                    String::from("Pulled Hamstring · since 2026-09-20")
                ),
            ]
        );
    }

    #[test]
    fn build_dashboard_data_combines_squad_fixtures_finances_and_injuries() {
        let squad = vec![
            json!({
                "uid": 1,
                "name": "Captain",
                "age": 28,
                "team_slot": 0,
                "ability": { "current": 160 },
                "on_loan": false,
                "contract": { "end": "2026-12-31" },
                "suspensions": []
            })
            .to_string(),
            json!({
                "uid": 2,
                "name": "Loanee",
                "age": 22,
                "team_slot": 0,
                "ability": { "current": 140 },
                "on_loan": true,
                "contract": { "end": "2028-06-30" },
                "suspensions": [{ "matches": 1 }]
            })
            .to_string(),
            json!({
                "uid": 3,
                "name": "Youth Kid",
                "age": 17,
                "team_slot": 2,
                "ability": { "current": 90 },
                "on_loan": false,
                "contract": { "end": "2026-10-01" },
                "suspensions": []
            })
            .to_string(),
        ];

        let fixtures = vec![
            json!({
                "competition_id": 1,
                "date": "2026-08-15",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 681,
                "away_club_name": "Porto",
                "home_goals": 3,
                "away_goals": 1,
                "played": true
            })
            .to_string(),
            json!({
                "competition_id": 1,
                "date": "2026-09-01",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 682,
                "away_club_name": "Sporting",
                "played": false
            })
            .to_string(),
        ];

        let finances = vec![
            json!({
                "club_uid": 680,
                "month": "2026-07-01",
                "balance": 12_500_000,
                "total_income": 4_200_000,
                "total_expenditure": 3_100_000
            })
            .to_string(),
        ];

        let injuries = vec![
            json!({
                "kind": "typed",
                "player_uid": 1,
                "player_name": "Captain",
                "date": "2026-09-10",
                "type_name": "Twisted Knee"
            })
            .to_string(),
        ];

        let data = build_dashboard_data(
            Some(680),
            Some("Benfica".into()),
            Some("2026-08-25".into()),
            &squad,
            &fixtures,
            &finances,
            &injuries,
            4,
        );

        assert_eq!(data.club_name.as_deref(), Some("Benfica"));
        assert_eq!(data.club_uid, Some(680));
        assert_eq!(data.squad_first_team, 2);
        assert_eq!(data.squad_total, 3);
        assert_eq!(data.avg_age, Some(25.0));
        assert_eq!(data.avg_ca, Some(150.0));
        assert_eq!(data.expiring_6m, 1);
        assert_eq!(data.loaned_in, 1);
        assert_eq!(data.loaned_out, 4);
        assert_eq!(data.suspended, 1);
        assert_eq!(data.injured_count, 1);
        assert_eq!(data.next_match.as_ref().unwrap().opponent, "Sporting");
        assert_eq!(data.recent_results.len(), 1);
        assert_eq!(data.recent_results[0].result_tag, Some("W"));
        assert_eq!(data.latest_finance_month.as_deref(), Some("2026-07-01"));
        assert_eq!(data.latest_balance, Some(12_500_000));
        assert_eq!(data.latest_income, Some(4_200_000));
        assert_eq!(data.latest_expenditure, Some(3_100_000));
    }

    #[test]
    fn dashboard_view_tracks_save_lifecycle_and_ignores_stale_outcomes() {
        let mut view = DashboardView::new();
        let save_a = PathBuf::from("/saves/a.fm");
        let save_b = PathBuf::from("/saves/b.fm");

        assert!(view.begin(&save_a));
        assert!(view.is_reading());
        assert!(!view.begin(&save_a));

        view.finish(&save_b, DashboardData::default());
        assert!(view.is_reading(), "stale finish for save_b must be ignored");

        view.failed(&save_b, "stale error".into());
        assert!(view.is_reading());
        assert_eq!(view.error(), None);

        view.finish(
            &save_a,
            DashboardData {
                club_name: Some("Benfica".into()),
                ..Default::default()
            },
        );
        assert!(!view.is_reading());
        assert_eq!(view.data().unwrap().club_name.as_deref(), Some("Benfica"));

        view.reset();
        assert!(view.data().is_none());
        assert!(view.begin(&save_a));
    }

    #[test]
    fn build_dashboard_data_with_competitions_resolves_fixture_competition_labels() {
        let fixtures = vec![
            json!({
                "competition_id": 45,
                "round": "quarter_final",
                "date": "2026-09-01",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 682,
                "away_club_name": "Sporting",
                "played": false
            })
            .to_string(),
        ];
        let mut comp_names = HashMap::new();
        comp_names.insert(45, String::from("Taça de Portugal"));

        let data = build_dashboard_data_with_competitions(
            Some(680),
            Some("Benfica".into()),
            Some("2026-08-25".into()),
            &[],
            &fixtures,
            &[],
            &[],
            0,
            &comp_names,
        );
        assert_eq!(
            data.next_match.as_ref().unwrap().competition,
            "Taça de Portugal · Quarter Final"
        );
    }
}
