//! Pure-Rust parsers for the Home Dashboard and Fixtures views.

use chrono::{Months, NaiveDate};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

use super::labels;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureRow {
    pub fixture_uid: Option<i64>,
    pub opponent_uid: Option<i64>,
    pub competition_id: Option<i64>,
    pub date: String,
    pub competition: String,
    pub opponent: String,
    pub venue: String,
    pub played: bool,
    pub score: Option<String>,
    pub result_tag: Option<&'static str>,
    pub goals_for: Option<i64>,
    pub goals_against: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InjuredPlayer {
    pub player_uid: u64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub position: String,
    pub detail: String,
    pub return_estimate: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractAlert {
    pub player_uid: u64,
    pub unique_id: Option<i64>,
    pub name: String,
    pub position: String,
    pub age: Option<u32>,
    pub contract_end: String,
    pub wage: Option<i64>,
}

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
    pub wage_spend: Option<i64>,
    pub expiring_6m: usize,
    pub expiring_contracts: Vec<ContractAlert>,
    pub injured_count: usize,
    pub injured_players: Vec<InjuredPlayer>,
    pub loaned_in: usize,
    pub loaned_out: usize,
    pub suspended: usize,
    pub latest_balance: Option<i64>,
    pub latest_income: Option<i64>,
    pub latest_expenditure: Option<i64>,
    pub latest_finance_month: Option<String>,
}

fn ts<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v[k].as_str().map(str::trim).filter(|s| !s.is_empty())
}

pub fn parse_competition_names(comp_jsons: &[String]) -> HashMap<u64, String> {
    comp_jsons
        .iter()
        .filter_map(|raw| {
            let v: Value = serde_json::from_str(raw).ok()?;
            let name = ts(&v, "name").or_else(|| ts(&v, "short_name"))?;
            let id = ["id", "competition_id", "uid", "database_id"]
                .iter()
                .find_map(|k| v[*k].as_u64())?;
            Some((id, name.to_owned()))
        })
        .collect()
}

fn competition_label(row: &Value, comps: &HashMap<u64, String>) -> String {
    let cid = row["competition_id"].as_u64();
    let cname = ts(row, "competition_name")
        .map(str::to_owned)
        .or_else(|| cid.and_then(|id| comps.get(&id).cloned()));
    let round = ts(row, "round")
        .filter(|r| !r.eq_ignore_ascii_case("unknown"))
        .map(labels::label)
        .filter(|r| !r.is_empty());
    match (cname, round) {
        (Some(n), Some(r)) => format!("{n} · {r}"),
        (Some(n), None) | (None, Some(n)) => n,
        (None, None) => cid
            .map(|id| format!("Comp #{id}"))
            .or_else(|| row["stage_id"].as_u64().map(|s| format!("Stage #{s}")))
            .unwrap_or_else(|| "—".into()),
    }
}

fn matches_club(row: &Value, keys: (&str, &str, &str), uid: u32, name: &str) -> bool {
    row[keys.0].as_u64().map_or_else(
        || {
            !name.trim().is_empty()
                && (ts(row, keys.1).is_some_and(|n| n.eq_ignore_ascii_case(name))
                    || ts(row, keys.2).is_some_and(|n| n.eq_ignore_ascii_case(name)))
        },
        |u| u == u64::from(uid),
    )
}

fn raw_may_match(raw: &str, uid: &str, name: &str) -> bool {
    if raw.contains('\\') {
        return true;
    }
    let uid_found = raw.match_indices(uid).any(|(start, _)| {
        let (prefix, rest) = raw.split_at(start);
        if rest
            .as_bytes()
            .get(uid.len())
            .is_some_and(u8::is_ascii_digit)
        {
            return false;
        }
        let Some(key) = prefix.trim_end().strip_suffix(':').map(str::trim_end) else {
            return false;
        };
        key.ends_with("\"home_club_uid\"") || key.ends_with("\"away_club_uid\"")
    });
    let name_matches = |first: char| {
        raw.match_indices(first).any(|(start, _)| {
            raw.as_bytes()
                .get(start..start + name.len())
                .is_some_and(|bytes| bytes.eq_ignore_ascii_case(name.as_bytes()))
        })
    };
    uid_found
        || name.chars().next().is_some_and(|first| {
            let lower = first.to_ascii_lowercase();
            let upper = first.to_ascii_uppercase();
            name_matches(lower) || (lower != upper && name_matches(upper))
        })
}

fn sort_fixtures(rows: &mut [FixtureRow], desc: bool) {
    rows.sort_by(|a, b| {
        let dt = if desc {
            b.date.cmp(&a.date)
        } else {
            a.date.cmp(&b.date)
        };
        a.date
            .is_empty()
            .cmp(&b.date.is_empty())
            .then(dt)
            .then(a.opponent.cmp(&b.opponent))
            .then(a.competition.cmp(&b.competition))
    });
}

pub fn parse_club_fixtures_with_competitions(
    jsons: &[String],
    club_uid: u32,
    club_name: &str,
    save_date: Option<&str>,
    comps: &HashMap<u64, String>,
) -> (Vec<FixtureRow>, Vec<FixtureRow>) {
    let uid_needle = club_uid.to_string();
    let name_needle = club_name.trim();
    let mut tagged: Vec<(bool, FixtureRow)> = Vec::new();
    for raw in jsons
        .iter()
        .map(String::as_str)
        .filter(|r| raw_may_match(r, &uid_needle, name_needle))
    {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let home = matches_club(
            &v,
            ("home_club_uid", "home_club_name", "home_club_short_name"),
            club_uid,
            club_name,
        );
        if !home
            && !matches_club(
                &v,
                ("away_club_uid", "away_club_name", "away_club_short_name"),
                club_uid,
                club_name,
            )
        {
            continue;
        }
        let ft = v[if home {
            "home_team_slot"
        } else {
            "away_team_slot"
        }]
        .as_u64()
        .is_none_or(|s| s == 0);
        let date = ts(&v, "date").unwrap_or_default().to_owned();
        let (hg, ag) = (v["home_goals"].as_i64(), v["away_goals"].as_i64());
        let played = v["played"]
            .as_bool()
            .unwrap_or(hg.is_some() && ag.is_some());
        if !played
            && let Some(today) = save_date
            && !date.is_empty()
            && date.as_str() < today
        {
            continue;
        }
        let (os, ol) = if home {
            ("away_club_short_name", "away_club_name")
        } else {
            ("home_club_short_name", "home_club_name")
        };
        let opponent = ts(&v, os)
            .or_else(|| ts(&v, ol))
            .unwrap_or("Unknown")
            .to_owned();
        let venue = if v["is_neutral_venue"].as_bool() == Some(true) {
            "Neutral"
        } else if home {
            "Home"
        } else {
            "Away"
        }
        .into();
        let (goals_for, goals_against, score, result_tag) = match (played, hg, ag) {
            (true, Some(h), Some(a)) => {
                let (gf, ga) = if home { (h, a) } else { (a, h) };
                let tag = match gf.cmp(&ga) {
                    std::cmp::Ordering::Greater => "W",
                    std::cmp::Ordering::Less => "L",
                    _ => "D",
                };
                (Some(gf), Some(ga), Some(format!("{gf}-{ga}")), Some(tag))
            }
            _ => (None, None, None, None),
        };
        tagged.push((
            ft,
            FixtureRow {
                fixture_uid: v["fixture_uid"].as_i64().or_else(|| v["uid"].as_i64()),
                opponent_uid: v[if home {
                    "away_club_uid"
                } else {
                    "home_club_uid"
                }]
                .as_i64(),
                competition_id: v["competition_id"].as_i64(),
                date,
                competition: competition_label(&v, comps),
                opponent,
                venue,
                played,
                score,
                result_tag,
                goals_for,
                goals_against,
            },
        ));
    }
    let has_ft = tagged.iter().any(|(ft, _)| *ft);
    let (mut played, mut upcoming): (Vec<_>, Vec<_>) = tagged
        .into_iter()
        .filter(|(ft, _)| !has_ft || *ft)
        .map(|(_, r)| r)
        .partition(|r| r.played);
    sort_fixtures(&mut upcoming, false);
    sort_fixtures(&mut played, true);
    (upcoming, played)
}

pub type LatestFinance = (Option<String>, Option<i64>, Option<i64>, Option<i64>);

pub fn parse_finances_latest(jsons: &[String], club_uid: u32) -> LatestFinance {
    let target = Some(u64::from(club_uid));
    let mut best: Option<LatestFinance> = None;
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
    meta: &HashMap<u64, (Option<i64>, String)>,
    in_game_date: Option<&str>,
) -> Vec<InjuredPlayer> {
    let mut by_p: HashMap<u64, InjuredPlayer> = HashMap::new();
    for raw in jsons {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let Some(uid) = v["player_uid"].as_u64().filter(|u| squad.contains(u)) else {
            continue;
        };
        let date = ts(&v, "date").unwrap_or_default().to_owned();
        let kind = v["kind"].as_str().unwrap_or("typed");
        if !fm_core::injuries::is_active_typed_row(
            kind,
            (!date.is_empty()).then_some(date.as_str()),
            in_game_date,
        ) {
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
        let (unique_id, position) = meta.get(&uid).cloned().unwrap_or((None, String::new()));
        if by_p
            .get(&uid)
            .is_none_or(|prev| date.as_str() >= prev.return_estimate.as_str())
        {
            by_p.insert(
                uid,
                InjuredPlayer {
                    player_uid: uid,
                    unique_id,
                    name,
                    position,
                    detail: label,
                    return_estimate: date,
                },
            );
        }
    }
    let mut out: Vec<_> = by_p.into_values().collect();
    out.sort_by(|a, b| {
        a.return_estimate
            .is_empty()
            .cmp(&b.return_estimate.is_empty())
            .then(a.return_estimate.cmp(&b.return_estimate))
            .then(a.name.cmp(&b.name))
    });
    out
}

pub fn injured_uid_set(
    jsons: &[String],
    squad: &HashSet<u64>,
    in_game_date: Option<&str>,
) -> HashSet<u64> {
    let mut out = HashSet::new();
    for raw in jsons {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let Some(uid) = v["player_uid"].as_u64().filter(|u| squad.contains(u)) else {
            continue;
        };
        let date = ts(&v, "date");
        let kind = v["kind"].as_str().unwrap_or("typed");
        if fm_core::injuries::is_active_typed_row(kind, date, in_game_date) {
            out.insert(uid);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn build_dashboard_data(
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
    let (mut uids, mut names, mut meta) = (
        HashSet::with_capacity(d.squad_total),
        HashMap::with_capacity(d.squad_total),
        HashMap::with_capacity(d.squad_total),
    );
    let (mut age_s, mut age_n, mut ca_s, mut ca_n) = (0.0f64, 0usize, 0.0f64, 0usize);
    let (mut wage_sum, mut wage_n) = (0i64, 0usize);
    let mut expiring: Vec<ContractAlert> = Vec::new();
    for p in &players {
        let pos = ts(p, "position")
            .or_else(|| {
                p["positions"]
                    .as_array()
                    .and_then(|arr| arr.first())
                    .and_then(Value::as_str)
            })
            .unwrap_or("")
            .to_owned();
        let uniq = p["unique_id"].as_i64().filter(|&id| id > 0);
        if let Some(u) = p["uid"].as_u64() {
            uids.insert(u);
            if let Some(n) = ts(p, "name") {
                names.insert(u, n.into());
            }
            meta.insert(u, (uniq, pos.clone()));
        }
        if d.squad_first_team > 0 && !is_ft(p) {
            continue;
        }
        if let Some(w) = p["contract"]["wage"].as_i64().filter(|&w| w > 0) {
            wage_sum = wage_sum.saturating_add(w);
            wage_n += 1;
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
            if let Some(u) = p["uid"].as_u64() {
                expiring.push(ContractAlert {
                    player_uid: u,
                    unique_id: uniq,
                    name: ts(p, "name").unwrap_or("Unknown").to_owned(),
                    position: pos,
                    age: p["age"].as_u64().and_then(|a| u32::try_from(a).ok()),
                    contract_end: es.to_owned(),
                    wage: p["contract"]["wage"].as_i64().filter(|&w| w > 0),
                });
            }
        }
    }
    expiring.sort_by(|a, b| {
        a.contract_end
            .cmp(&b.contract_end)
            .then(a.name.cmp(&b.name))
    });
    expiring.truncate(12);
    d.expiring_contracts = expiring;
    d.wage_spend = (wage_n > 0).then_some(wage_sum);
    d.avg_age = (age_n > 0).then(|| age_s / age_n as f64);
    d.avg_ca = (ca_n > 0).then(|| ca_s / ca_n as f64);
    if let Some(uid) = d.club_uid {
        let (up, pl) = parse_club_fixtures_with_competitions(
            fixtures,
            uid,
            d.club_name.as_deref().unwrap_or(""),
            d.in_game_date.as_deref(),
            comps,
        );
        d.next_match = up.into_iter().next();
        d.recent_results = pl.into_iter().take(5).collect();
        (
            d.latest_finance_month,
            d.latest_balance,
            d.latest_income,
            d.latest_expenditure,
        ) = parse_finances_latest(finances, uid);
    }
    d.injured_players =
        parse_club_injuries(injuries, &uids, &names, &meta, d.in_game_date.as_deref());
    d.injured_count = d.injured_players.len();
    d
}

#[cfg(test)]
mod round2_tests {
    use super::*;

    #[test]
    fn dashboard_keeps_first_team_wage_spend_and_structured_alerts() {
        let squad = vec![
            r#"{"uid":10,"unique_id":1001,"name":"Starter","age":24,"position":"MC","team_slot":0,"ability":{"current":150},"contract":{"wage":50000,"end":"2026-10-01"}}"#.to_owned(),
            r#"{"uid":20,"unique_id":2002,"name":"Youth","age":17,"position":"ST","team_slot":2,"ability":{"current":90},"contract":{"wage":10000,"end":"2026-09-01"}}"#.to_owned(),
        ];
        let injuries = vec![
            r#"{"player_uid":10,"kind":"typed","type_name":"Sprain","date":"2026-08-01"}"#
                .to_owned(),
        ];
        let data = build_dashboard_data(
            Some(1),
            Some("Test FC".into()),
            Some("2026-07-10".into()),
            &squad,
            &[],
            &[],
            &injuries,
            0,
            &HashMap::new(),
        );
        assert_eq!(data.wage_spend, Some(50_000));
        assert_eq!(data.expiring_contracts.len(), 1);
        assert_eq!(data.expiring_contracts[0].player_uid, 10);
        assert_eq!(data.expiring_contracts[0].age, Some(24));
        assert_eq!(data.injured_players.len(), 1);
        assert_eq!(data.injured_players[0].player_uid, 10);
        assert_eq!(data.injured_players[0].unique_id, Some(1001));
    }
}
