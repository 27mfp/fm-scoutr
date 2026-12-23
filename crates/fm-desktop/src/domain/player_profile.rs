//! Football Manager player-profile taxonomy, valuation, radar scoring, and season history.

use serde_json::{Map, Value};
use std::collections::HashSet;

use super::labels;

pub struct AttributeGroup {
    pub label: &'static str,
    pub keys: &'static [&'static str],
}

macro_rules! grp {
    ($l:literal => $($k:literal),+) => { AttributeGroup { label: $l, keys: &[$($k),+] } };
}

pub const ATTRIBUTE_GROUPS: [AttributeGroup; 5] = [
    grp!("Technical" => "crossing", "dribbling", "finishing", "first_touch", "heading", "long_shots", "marking", "passing", "tackling", "technique"),
    grp!("Mental" => "aggression", "anticipation", "bravery", "composure", "concentration", "decisions", "determination", "flair", "leadership", "off_the_ball", "positioning", "teamwork", "vision", "work_rate"),
    grp!("Physical" => "acceleration", "agility", "balance", "jumping_reach", "natural_fitness", "pace", "stamina", "strength"),
    grp!("Goalkeeping" => "aerial_reach", "command_of_area", "communication", "eccentricity", "handling", "kicking", "one_on_ones", "punching", "reflexes", "rushing_out", "throwing"),
    grp!("Set Pieces" => "corners", "free_kick_taking", "long_throws", "penalty_taking"),
];

pub const HIDDEN_ATTRIBUTES: [&str; 5] = [
    "consistency",
    "dirtiness",
    "important_matches",
    "injury_proneness",
    "versatility",
];

pub fn attribute_label(key: &str) -> String {
    match key {
        "long_shots" => "Long Shots".into(),
        "penalty_taking" => "Penalty Taking".into(),
        "one_on_ones" => "One on Ones".into(),
        "rushing_out" => "Rushing Out".into(),
        _ => labels::label(key),
    }
}

/// 6-axis scouting radar scores scaled 0..=100 from FM 1..=20 attributes.
pub struct RadarScores {
    pub attacking: f64,
    pub technical: f64,
    pub mental: f64,
    pub physical: f64,
    pub defending: f64,
    pub speed: f64,
}

pub fn compute_radar(attrs: &Map<String, Value>) -> RadarScores {
    let avg = |keys: &[&str]| -> f64 {
        let mut sum = 0.0;
        let mut count = 0.0;
        for &k in keys {
            if let Some(v) = attrs.get(k).and_then(Value::as_f64) {
                sum += (v.clamp(1.0, 20.0) / 20.0) * 100.0;
                count += 1.0;
            }
        }
        if count > 0.0 {
            (sum / count * 10.0).round() / 10.0
        } else {
            0.0
        }
    };
    RadarScores {
        attacking: avg(&[
            "finishing",
            "off_the_ball",
            "composure",
            "long_shots",
            "flair",
        ]),
        technical: avg(&[
            "passing",
            "first_touch",
            "dribbling",
            "technique",
            "crossing",
            "vision",
        ]),
        mental: avg(&[
            "decisions",
            "anticipation",
            "concentration",
            "teamwork",
            "work_rate",
            "determination",
        ]),
        physical: avg(&[
            "strength",
            "stamina",
            "balance",
            "jumping_reach",
            "natural_fitness",
            "agility",
        ]),
        defending: avg(&[
            "tackling",
            "marking",
            "positioning",
            "heading",
            "bravery",
            "aggression",
        ]),
        speed: avg(&["pace", "acceleration", "agility"]),
    }
}

pub fn estimate_market_value(
    age: Option<i64>,
    ca: Option<i64>,
    pa: Option<i64>,
    wage: Option<i64>,
    contract_end: Option<&str>,
    save_year: Option<i32>,
) -> Option<(i64, i64)> {
    const DECAY: [f64; 8] = [0.78, 0.62, 0.48, 0.35, 0.24, 0.16, 0.11, 0.07];
    const CF: [f64; 6] = [0.25, 0.55, 0.85, 1.00, 1.10, 1.18];
    const STEPS: [(f64, i64); 4] = [(1e7, 500_000), (1e6, 100_000), (1e5, 10_000), (1e4, 1_000)];
    let ca = ca.filter(|&c| c > 0)?.clamp(0, 200);
    let yw = match age {
        Some(a) if a <= 18 => 0.45,
        Some(19..=20) => 0.35,
        Some(21..=22) => 0.25,
        Some(23) => 0.15,
        _ => 0.0,
    };
    let head = pa
        .filter(|&p| p > ca && yw > 0.0)
        .map_or(0.0, |p| (p.clamp(ca, 200) - ca) as f64);
    let base = ((ca as f64 + head * yw).min(200.0) / 200.0).powf(6.2) * 200_000_000.0;
    let age_f = match age {
        None => 1.0,
        Some(a) if a <= 20 => 0.92,
        Some(21..=23) => 1.04,
        Some(24..=27) => 1.08,
        Some(28..=29) => 0.94,
        Some(a) => DECAY[((a - 30) as usize).min(7)],
    };
    let cf = match (contract_end.and_then(parse_iso_year), save_year) {
        (Some(end), Some(cur)) => CF[end.saturating_sub(cur).clamp(0, 5) as usize],
        _ => 1.0,
    };
    let est = base * age_f * cf;
    let mid = wage.filter(|&w| w > 0).map_or(est, |w| {
        let imp = (w as f64 * 234.0 * age_f.clamp(0.25, 1.1) * cf).clamp(est * 0.25, est * 2.5);
        est * 0.75 + imp * 0.25
    });
    let sp = if head >= 20.0 { 0.22 } else { 0.18 };
    let rlo = (mid * (1.0 - sp)).max(1_000.0);
    let rhi = (mid * (1.0 + sp)).max(rlo + 1_000.0);
    let step = |v: f64| {
        STEPS
            .iter()
            .find(|&&(t, _)| v >= t)
            .map_or(500, |&(_, s)| s)
    };
    let rnd = |v: f64| ((v / step(v) as f64).round() * step(v) as f64) as i64;
    let lo = rnd(rlo).max(1_000);
    Some((lo, rnd(rhi).max(lo + step(rhi))))
}

fn parse_iso_year(date: &str) -> Option<i32> {
    let b = date.trim().as_bytes();
    let ok = b.len() >= 4 && b[..4].iter().all(u8::is_ascii_digit);
    ok.then(|| std::str::from_utf8(&b[..4]).ok()?.parse().ok())?
}

pub fn potential_range_label(json: &Value) -> Option<String> {
    let c = json.get("ability")?.get("potential_range_code")?.as_i64()?;
    match c {
        0.. => None,
        -10..=-1 => Some(format!("{c} ({}–{})", (-c * 20 - 30).max(0), -c * 20)),
        -95..=-15 if (-c) % 10 == 5 => {
            let n = (-c) / 10;
            Some(format!("-{n}.5 ({}–{})", n * 20 - 20, n * 20 + 10))
        }
        _ => Some(c.to_string()),
    }
}

fn raw_pct(json: &Value, key: &str) -> Option<u8> {
    let r = json.get(key)?.as_i64()?;
    (r >= 0).then(|| (((r as u64).min(10_000) + 50) / 100) as u8)
}

pub fn condition_percent(json: &Value) -> Option<u8> {
    raw_pct(json, "raw_condition")
}

pub fn sharpness_percent(json: &Value) -> Option<u8> {
    raw_pct(json, "raw_match_sharpness")
}

pub fn reputation_summary(json: &Value) -> Vec<(&'static str, i64)> {
    let Some(rep) = json.get("reputation").and_then(Value::as_object) else {
        return Vec::new();
    };
    [("current", "Current"), ("home", "Home"), ("world", "World")]
        .into_iter()
        .filter_map(|(k, l)| Some((l, rep.get(k)?.as_i64()?)))
        .collect()
}

pub fn position_familiarity(json: &Value) -> Vec<(String, u8)> {
    let Some(pos) = json.get("positions").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out: Vec<_> = pos
        .iter()
        .filter_map(|(k, v)| {
            let r = u8::try_from(v.as_u64()?).ok().filter(|&r| r >= 10)?;
            let name = if k.eq_ignore_ascii_case("stc") {
                "ST".into()
            } else {
                k.to_ascii_uppercase()
            };
            Some((name, r))
        })
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

pub fn clause_is_monetary(kind: &str) -> bool {
    const EXCL: &str = "percentage,percent,sell_on,profit,salary_drop,wage_drop,wage_rise,salary_rise,extension,years,match_highest_earner";
    let n = kind.trim().to_ascii_lowercase();
    let end = n.ends_with("_fee") || n.ends_with("_bonus");
    let keep = end || n.contains("release") || n.contains("seasonal_landmark");
    !n.is_empty() && n != "unknown" && keep && !EXCL.split(',').any(|s| n.contains(s))
}

pub fn clause_display_label(kind: &str, code: Option<u64>) -> String {
    const MAP: &str = "minimum_fee_release=Minimum Fee Release Clause|release_clause=Minimum Fee Release Clause|minimum_fee_release_foreign=Foreign Club Release Clause|foreign_club_release=Foreign Club Release Clause|minimum_fee_release_domestic=Domestic Club Release Clause|minimum_fee_release_domestic_higher_division=Higher Division Release Clause|relegation_release=Relegation Release Clause|non_promotion_release=Non-Promotion Release Clause|top_division_relegation_salary_drop=Relegation Wage Drop|optional_extension_by_club=Optional Club Extension|appearance_fee=Appearance Fee|shutout_bonus=Clean Sheet Bonus|clean_sheet_bonus=Clean Sheet Bonus|international_cap_bonus=International Cap Bonus|unused_substitute_fee=Unused Substitute Fee|seasonal_landmark_combined_goals_and_assists=Goals & Assists Landmark Bonus";
    let fb = || {
        code.map_or_else(
            || "Contract Clause".into(),
            |c| format!("Special Clause (#{c})"),
        )
    };
    let t = kind.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("unknown") {
        return fb();
    }
    let low = t.to_ascii_lowercase();
    if let Some((_, lbl)) = MAP
        .split('|')
        .filter_map(|p| p.split_once('='))
        .find(|&(k, _)| k == low)
    {
        return lbl.into();
    }
    match labels::label(t) {
        f if f.is_empty() || f.eq_ignore_ascii_case("unknown") => fb(),
        f => f,
    }
}

pub fn clean_traits(json: &Value) -> (Vec<String>, usize) {
    let Some(items) = json.get("traits").and_then(Value::as_array) else {
        return (Vec::new(), 0);
    };
    let (mut named, mut seen, mut unmapped) = (Vec::new(), HashSet::new(), 0);
    for raw in items.iter().filter_map(Value::as_str).map(str::trim) {
        if raw.eq_ignore_ascii_case("unknown") {
            unmapped += 1;
        } else if !raw.is_empty() {
            let f = labels::label(raw);
            if !f.is_empty() && seen.insert(f.to_ascii_lowercase()) {
                named.push(f);
            }
        }
    }
    (named, unmapped)
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeasonLine {
    pub season: Option<i64>,
    pub club: Option<String>,
    pub kind: &'static str,
    pub appearances: Option<i64>,
    pub goals: Option<i64>,
    pub assists: Option<i64>,
    pub rating: Option<f64>,
}

pub fn season_lines(rows: &[String]) -> Vec<SeasonLine> {
    const KINDS: [&str; 5] = [
        "league",
        "cup",
        "continental",
        "international",
        "non_competitive",
    ];
    const LBLS: [&str; 5] = ["League", "Cup", "Continental", "International", "Friendly"];
    let mut ls: Vec<(usize, usize, SeasonLine)> = rows
        .iter()
        .enumerate()
        .filter_map(|(ix, row)| {
            let Value::Object(o) = serde_json::from_str(row).ok()? else {
                return None;
            };
            let num = |k| o.get(k)?.as_i64();
            let txt = |k| {
                let s = o.get(k)?.as_str()?;
                (!s.trim().is_empty()).then(|| s.to_owned())
            };
            let k = o.get("kind").and_then(Value::as_str).unwrap_or("");
            let rank = KINDS.iter().position(|&x| x == k).unwrap_or(5);
            let appearances = match (num("starts"), num("substitute_appearances")) {
                (None, None) => None,
                (s, sub) => Some(s.unwrap_or(0) + sub.unwrap_or(0)),
            };
            Some((
                rank,
                ix,
                SeasonLine {
                    season: num("season_year"),
                    club: txt("club_short_name").or_else(|| txt("club_name")),
                    kind: LBLS.get(rank).copied().unwrap_or("Other"),
                    appearances,
                    goals: num("goals"),
                    assists: num("assists"),
                    rating: o.get("average_rating").and_then(Value::as_f64),
                },
            ))
        })
        .collect();
    ls.sort_by_key(|a| (std::cmp::Reverse(a.2.season), a.0, a.1));
    ls.into_iter().map(|(_, _, l)| l).collect()
}
