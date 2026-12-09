//! Window-free state and data parsers for the Manager Home Dashboard (`DashboardView`).

use super::fixtures_view::{FixtureRow, parse_club_fixtures_with_competitions};
use chrono::{Months, NaiveDate};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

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
#[derive(Debug, Default)]
pub struct DashboardView {
    pub save: Option<PathBuf>,
    pub reading: bool,
    pub error: Option<String>,
    pub data: Option<DashboardData>,
}
fn ts<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v[k].as_str().map(str::trim).filter(|s| !s.is_empty())
}
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(test), allow(dead_code))]
pub fn build_dashboard_data(
    uid: Option<u32>,
    name: Option<String>,
    date: Option<String>,
    squad: &[String],
    fixtures: &[String],
    finances: &[String],
    injuries: &[String],
    loaned_out: usize,
) -> DashboardData {
    build_dashboard_data_with_competitions(
        uid,
        name,
        date,
        squad,
        fixtures,
        finances,
        injuries,
        loaned_out,
        &HashMap::new(),
    )
}

pub fn parse_finances_latest(
    jsons: &[String],
    club_uid: u32,
) -> (Option<String>, Option<i64>, Option<i64>, Option<i64>) {
    let target = Some(u64::from(club_uid));
    let mut best: Option<(Option<String>, Option<i64>, Option<i64>, Option<i64>)> = None;
    for raw in jsons {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        if v["club_uid"].as_u64() != target {
            continue;
        }
        let m = ts(&v, "month").map(str::to_owned);
        let newer = match (&best, &m) {
            (None, _) | (Some((None, ..)), _) => true,
            (Some((Some(p), ..)), Some(c)) => c.as_str() >= p.as_str(),
            _ => false,
        };
        if newer {
            best = Some((
                m,
                v["balance"].as_i64(),
                v["total_income"].as_i64(),
                v["total_expenditure"].as_i64(),
            ));
        }
    }
    best.unwrap_or((None, None, None, None))
}

pub fn parse_club_injuries(
    jsons: &[String],
    squad: &HashSet<u64>,
    names: &HashMap<u64, String>,
    in_game_date: Option<&str>,
) -> Vec<(String, String)> {
    let today = in_game_date.and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());
    let mut by_p: HashMap<u64, (String, String, String)> = HashMap::new();
    for raw in jsons {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let Some(uid) = v["player_uid"].as_u64().filter(|u| squad.contains(u)) else {
            continue;
        };
        if v["kind"].as_str() == Some("history") {
            continue;
        }
        let date = ts(&v, "date").unwrap_or_default().to_owned();
        // FM keeps typed injury rows for ~7 days after their expected return date; skip rows
        // whose expected return is already before the save's in-game date.
        if let (Some(t), Ok(ret)) = (today, NaiveDate::parse_from_str(&date, "%Y-%m-%d"))
            && ret < t
        {
            continue;
        }
        let name = names
            .get(&uid)
            .cloned()
            .or_else(|| ts(&v, "player_name").map(str::to_owned))
            .unwrap_or_else(|| format!("Player #{uid}"));
        let label = ts(&v, "type_name")
            .map(str::to_owned)
            .or_else(|| v["type_id"].as_u64().map(|id| format!("Injury #{id}")))
            .unwrap_or_else(|| "Injured".into());
        let detail = if date.is_empty() {
            label
        } else {
            format!("{label} · until {date}")
        };
        if by_p
            .get(&uid)
            .is_none_or(|(_, _, prev)| date.as_str() >= prev.as_str())
        {
            by_p.insert(uid, (name, detail, date));
        }
    }
    let mut out: Vec<_> = by_p.into_values().collect();
    out.sort_by(|a, b| {
        a.2.is_empty()
            .cmp(&b.2.is_empty())
            .then(a.2.cmp(&b.2))
            .then(a.0.cmp(&b.0))
    });
    out.into_iter().map(|(n, d, _)| (n, d)).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn build_dashboard_data_with_competitions(
    club_uid: Option<u32>,
    club_name: Option<String>,
    in_game_date: Option<String>,
    squad: &[String],
    fixtures: &[String],
    finances: &[String],
    injuries: &[String],
    loaned_out: usize,
    comps: &HashMap<u64, String>,
) -> DashboardData {
    let players: Vec<Value> = squad
        .iter()
        .filter_map(|r| serde_json::from_str::<Value>(r).ok())
        .filter(Value::is_object)
        .collect();
    let is_ft = |v: &Value| v["team_slot"].as_u64() == Some(0);
    let mut d = DashboardData {
        club_name,
        club_uid,
        in_game_date,
        loaned_out,
        squad_total: players.len(),
        squad_first_team: players.iter().filter(|v| is_ft(v)).count(),
        ..Default::default()
    };
    let today = d
        .in_game_date
        .as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
    let deadline = today.and_then(|t| t.checked_add_months(Months::new(6)));
    let (mut uids, mut names) = (
        HashSet::with_capacity(d.squad_total),
        HashMap::with_capacity(d.squad_total),
    );
    let (mut age_s, mut age_n, mut ca_s, mut ca_n) = (0.0f64, 0usize, 0.0f64, 0usize);
    for p in &players {
        if let Some(u) = p["uid"].as_u64() {
            uids.insert(u);
            if let Some(n) = ts(p, "name") {
                names.insert(u, n.into());
            }
        }
        if d.squad_first_team > 0 && !is_ft(p) {
            continue;
        }
        if let Some(a) = p["age"].as_u64() {
            (age_s, age_n) = (age_s + a as f64, age_n + 1);
        }
        if let Some(c) = p["ability"]["current"].as_u64() {
            (ca_s, ca_n) = (ca_s + c as f64, ca_n + 1);
        }
        d.loaned_in += usize::from(p["on_loan"].as_bool() == Some(true));
        d.suspended += usize::from(p["suspensions"].as_array().is_some_and(|s| !s.is_empty()));
        if let (Some(t), Some(dl), Some(es)) = (today, deadline, p["contract"]["end"].as_str())
            && NaiveDate::parse_from_str(es, "%Y-%m-%d").is_ok_and(|end| (t..=dl).contains(&end))
        {
            d.expiring_6m += 1;
        }
    }
    (d.avg_age, d.avg_ca) = (
        (age_n > 0).then(|| age_s / age_n as f64),
        (ca_n > 0).then(|| ca_s / ca_n as f64),
    );
    if let Some(uid) = d.club_uid {
        let (up, pl) = parse_club_fixtures_with_competitions(
            fixtures,
            uid,
            d.club_name.as_deref().unwrap_or(""),
            d.in_game_date.as_deref(),
            comps,
        );
        (d.next_match, d.recent_results) =
            (up.into_iter().next(), pl.into_iter().take(5).collect());
        (
            d.latest_finance_month,
            d.latest_balance,
            d.latest_income,
            d.latest_expenditure,
        ) = parse_finances_latest(finances, uid);
    }
    d.injured_players = parse_club_injuries(injuries, &uids, &names, d.in_game_date.as_deref());
    d.injured_count = d.injured_players.len();
    d
}

impl DashboardView {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn finish(&mut self, save: &Path, data: DashboardData) {
        if self.save.as_deref() == Some(save) {
            (self.reading, self.error, self.data) = (false, None, Some(data));
        }
    }
    pub fn failed(&mut self, save: &Path, error: String) {
        if self.save.as_deref() == Some(save) {
            (self.reading, self.error) = (false, Some(error));
        }
    }
    pub fn reset(&mut self) {
        *self = Self::default();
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

    pub fn begin(&mut self, save: &Path) -> bool {
        if self.save.as_deref() == Some(save)
            && (self.reading || self.data.is_some() || self.error.is_some())
        {
            return false;
        }
        *self = Self {
            save: Some(save.to_path_buf()),
            reading: true,
            ..Default::default()
        };
        true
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
            // Expired typed injury (returned before the save's in-game date) -> must NOT count
            json!({
                "kind": "typed",
                "player_uid": 13,
                "player_name": "Recovered Winger",
                "date": "2026-09-01",
                "type_id": 34,
                "type_name": "Groin Strain"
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

        let squad_uids: HashSet<u64> = [10, 11, 12, 13].into_iter().collect();
        let mut names = HashMap::new();
        names.insert(10, String::from("Antonio Silva"));

        let injuries = parse_club_injuries(&rows, &squad_uids, &names, Some("2026-09-05"));
        assert_eq!(
            injuries,
            vec![
                (
                    String::from("Diogo"),
                    String::from("Sprained Ankle · until 2026-09-05")
                ),
                (
                    String::from("Antonio Silva"),
                    String::from("Pulled Hamstring · until 2026-09-20")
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
