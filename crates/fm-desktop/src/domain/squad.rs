//! Pure-Rust Squad row parsing, overview analytics, and positional Depth Chart builder.

use chrono::{Months, NaiveDate};
use serde_json::Value;

pub const DEPTH_LINES: [&str; 10] = [
    "GK", "DL", "DC", "DR", "DM", "MC", "AML", "AMC", "AMR", "ST",
];

#[derive(Debug, Clone)]
pub struct ParsedSquadPlayer {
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
    pub condition: Option<u8>,
    pub sharpness: Option<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct SquadOverviewParsed {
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
}

pub fn parse_managed_club(row: &str) -> Option<(u32, String)> {
    let v: Value = serde_json::from_str(row).ok()?;
    Some((
        v.get("club_uid")?.as_u64()? as u32,
        v.get("club_name")?.as_str().unwrap_or("").to_owned(),
    ))
}

pub fn parse_squad_rows(json_rows: &[String]) -> Vec<ParsedSquadPlayer> {
    let mut out: Vec<ParsedSquadPlayer> = json_rows
        .iter()
        .filter_map(|json| {
            let v: Value = serde_json::from_str(json).ok()?;
            let uid = v.get("uid")?.as_u64()?;
            let name = v
                .get("name")
                .and_then(Value::as_str)
                .map_or_else(|| format!("unnamed (uid {uid})"), str::to_owned);
            let positions: Vec<String> = v["natural_positions"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|s| {
                            if s.eq_ignore_ascii_case("STC") {
                                "ST".into()
                            } else {
                                s.to_ascii_uppercase()
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            let position = positions.first().cloned().unwrap_or_else(|| "-".into());
            let pct = |key: &str| {
                v.get(key)
                    .and_then(Value::as_i64)
                    .filter(|&r| r >= 0)
                    .map(|r| (((r as u64).min(10_000) + 50) / 100) as u8)
            };
            Some(ParsedSquadPlayer {
                uid,
                unique_id: v.get("unique_id").and_then(Value::as_i64),
                name,
                age: v.get("age").and_then(Value::as_i64),
                position,
                positions,
                ca: v["ability"]["current"].as_i64().unwrap_or(0),
                pa: v["ability"]["potential"].as_i64(),
                value: v.get("transfer_value").and_then(Value::as_i64),
                wage: v["contract"]["wage"].as_i64(),
                contract_end: v["contract"]["end"].as_str().map(str::to_owned),
                team_slot: v.get("team_slot").and_then(Value::as_u64).map(|n| n as u32),
                on_loan: v["on_loan"].as_bool() == Some(true),
                suspended: v["suspensions"].as_array().is_some_and(|s| !s.is_empty()),
                condition: pct("raw_condition"),
                sharpness: pct("raw_match_sharpness"),
            })
        })
        .collect();
    out.sort_by(|a, b| {
        (
            a.team_slot.unwrap_or(u32::MAX),
            std::cmp::Reverse(a.ca),
            a.name.to_lowercase(),
        )
            .cmp(&(
                b.team_slot.unwrap_or(u32::MAX),
                std::cmp::Reverse(b.ca),
                b.name.to_lowercase(),
            ))
    });
    out
}

pub fn analyze_overview(
    rows: &[ParsedSquadPlayer],
    save_date: Option<&str>,
) -> SquadOverviewParsed {
    let mut out = SquadOverviewParsed {
        total: rows.len(),
        ..Default::default()
    };
    let today = save_date.and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let deadline = today.and_then(|d| d.checked_add_months(Months::new(6)));
    let has_ft = rows.iter().any(|r| r.team_slot == Some(0));
    let (mut age_s, mut age_n) = (0.0f64, 0usize);
    let (mut ca_s, mut ca_n) = (0.0f64, 0usize);
    let (mut pa_s, mut pa_n) = (0.0f64, 0usize);

    for r in rows {
        let ft = r.team_slot == Some(0);
        if ft {
            out.first_team += 1;
        } else {
            out.youth_and_reserves += 1;
        }
        if has_ft && !ft {
            continue;
        }
        match r.position.as_str() {
            "GK" => out.gk += 1,
            "SW" | "DL" | "DC" | "DR" | "WBL" | "WBR" => out.def += 1,
            "DM" | "ML" | "MC" | "MR" | "AML" | "AMC" | "AMR" => out.mid += 1,
            "ST" | "STC" | "STL" | "STR" => out.fwd += 1,
            _ => {}
        }
        if let Some(a) = r.age {
            age_s += a as f64;
            age_n += 1;
        }
        if r.ca > 0 {
            ca_s += r.ca as f64;
            ca_n += 1;
        }
        if let Some(pa) = r.pa {
            pa_s += pa as f64;
            pa_n += 1;
        }
        out.loaned_in += usize::from(r.on_loan);
        out.suspended += usize::from(r.suspended);
        if let (Some(t), Some(dl), Some(end)) = (today, deadline, r.contract_end.as_deref())
            && NaiveDate::parse_from_str(end, "%Y-%m-%d").is_ok_and(|e| (t..=dl).contains(&e))
        {
            out.expiring_soon += 1;
        }
    }
    out.avg_age = (age_n > 0).then(|| age_s / age_n as f64);
    out.avg_ca = (ca_n > 0).then(|| ca_s / ca_n as f64);
    out.avg_pa = (pa_n > 0).then(|| pa_s / pa_n as f64);
    out
}

/// Map a player's primary natural position into one of the 10 depth-chart lanes.
pub fn canonical_depth_line(pos: &str) -> Option<&'static str> {
    match pos.to_ascii_uppercase().as_str() {
        "GK" => Some("GK"),
        "DL" | "WBL" => Some("DL"),
        "DC" | "SW" => Some("DC"),
        "DR" | "WBR" => Some("DR"),
        "DM" => Some("DM"),
        "MC" => Some("MC"),
        "AML" | "ML" => Some("AML"),
        "AMC" => Some("AMC"),
        "AMR" | "MR" => Some("AMR"),
        "ST" | "STC" | "STL" | "STR" => Some("ST"),
        _ => None,
    }
}
