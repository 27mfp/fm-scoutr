//! Football Manager player-profile taxonomy, field formatting, valuation, and season history.

use std::collections::HashSet;

use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ProfileSection {
    #[default]
    Attributes,
    Info,
    Traits,
    Contract,
    History,
}

type S = ProfileSection;

impl ProfileSection {
    pub const ALL: [S; 5] = [S::Attributes, S::Info, S::Traits, S::Contract, S::History];
    pub fn label(self) -> &'static str {
        ["Attributes", "Info", "Traits", "Contract", "History"][self as usize]
    }
    pub fn scroller_id(self, raw: bool) -> &'static str {
        match (raw, self) {
            (true, _) => "player-profile-raw",
            (_, Self::Attributes) => "player-profile-attributes-scroll",
            (_, Self::Info) => "player-profile-info-scroll",
            (_, Self::Traits) => "player-profile-traits-scroll",
            (_, Self::Contract) => "player-profile-contract-scroll",
            (_, Self::History) => "player-profile-history-scroll",
        }
    }
}

pub(crate) struct AttributeGroup {
    pub label: &'static str,
    pub keys: &'static [&'static str],
}

macro_rules! grp {
    ($l:literal => $($k:literal),+) => { AttributeGroup { label: $l, keys: &[$($k),+] } };
}

pub(crate) const ATTRIBUTE_GROUPS: [AttributeGroup; 5] = [
    grp!("Technical" => "crossing", "dribbling", "finishing", "first_touch", "heading", "long_shots", "marking", "passing", "tackling", "technique"),
    grp!("Mental" => "aggression", "anticipation", "bravery", "composure", "concentration", "decisions", "determination", "flair", "leadership", "off_the_ball", "positioning", "teamwork", "vision", "work_rate"),
    grp!("Physical" => "acceleration", "agility", "balance", "jumping_reach", "natural_fitness", "pace", "stamina", "strength"),
    grp!("Goalkeeping" => "aerial_reach", "command_of_area", "communication", "eccentricity", "handling", "kicking", "one_on_ones", "punching", "reflexes", "rushing_out", "throwing"),
    grp!("Set Pieces" => "corners", "free_kick_taking", "long_throws", "penalty_taking"),
];
pub(crate) const HIDDEN_ATTRIBUTES: [&str; 5] = [
    "consistency",
    "dirtiness",
    "important_matches",
    "injury_proneness",
    "versatility",
];

pub(crate) fn attribute_label(key: &str) -> String {
    match key {
        "long_shots" => "Long Shots".into(),
        "penalty_taking" => "Penalty Taking".into(),
        "one_on_ones" => "One on Ones".into(),
        "rushing_out" => "Rushing Out".into(),
        _ => crate::labels::label(key),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProfileField {
    pub depth: usize,
    pub label: String,
    pub value: FieldValue,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FieldValue {
    Heading,
    Text(String),
    Missing,
}

pub(crate) fn profile_fields(object: &Map<String, Value>) -> Vec<ProfileField> {
    let mut out = Vec::new();
    push_fields(object, 0, &mut out);
    out
}
macro_rules! pf {
    ($d:expr, $l:expr, $v:expr) => {
        ProfileField {
            depth: $d,
            label: $l,
            value: $v,
        }
    };
}
fn push_fields(object: &Map<String, Value>, d: usize, out: &mut Vec<ProfileField>) {
    let mut deferred = None;
    for (key, value) in object {
        if key == "unknown"
            && let Value::Object(n) = value
        {
            if !n.is_empty() {
                deferred = Some(n);
            }
            continue;
        }
        let lbl = crate::labels::label(key);
        match value {
            Value::Object(n) if !n.is_empty() => {
                out.push(pf!(d, lbl, FieldValue::Heading));
                push_fields(n, d + 1, out);
            }
            Value::Array(items) if items.iter().any(Value::is_object) => {
                out.push(pf!(
                    d,
                    format!("{lbl} · {}", items.len()),
                    FieldValue::Heading
                ));
                for (i, it) in items.iter().enumerate() {
                    let tag = format!("#{}", i + 1);
                    if let Value::Object(n) = it {
                        out.push(pf!(d + 1, tag, FieldValue::Heading));
                        push_fields(n, d + 2, out);
                    } else {
                        out.push(pf!(d + 1, tag, field_text(key, it)));
                    }
                }
            }
            other => out.push(pf!(d, lbl, field_text(key, other))),
        }
    }
    if let Some(n) = deferred {
        out.push(pf!(d, "Decoder internals".into(), FieldValue::Heading));
        push_fields(n, d + 1, out);
    }
}
fn fmt_str(key: &str, text: &str) -> String {
    const L: [&str; 4] = [
        "squad_status",
        "transfer_value_state",
        "end_source",
        "traits",
    ];
    if L.contains(&key) {
        crate::labels::label(text)
    } else {
        crate::labels::value(key, text)
    }
}
fn field_text(key: &str, value: &Value) -> FieldValue {
    let one = |it: &Value| match it {
        Value::String(s) => fmt_str(key, s),
        Value::Null => "—".into(),
        o => o.to_string(),
    };
    let text = match value {
        Value::Null | Value::Object(_) => return FieldValue::Missing,
        Value::Bool(b) => ["No", "Yes"][*b as usize].into(),
        Value::String(s) if s.trim().is_empty() => return FieldValue::Missing,
        Value::String(s) => fmt_str(key, s),
        Value::Number(n) => n.to_string(),
        Value::Array(items) if items.is_empty() => return FieldValue::Missing,
        Value::Array(items) if key == "traits" => match clean_trait_items(items) {
            (n, 0) if n.is_empty() => return FieldValue::Missing,
            (n, c) if n.is_empty() => format!("{c} unmapped"),
            (n, 0) => n.join(", "),
            (n, c) => format!("{} (+{c} unmapped)", n.join(", ")),
        },
        Value::Array(items) => items.iter().map(one).collect::<Vec<_>>().join(", "),
    };
    FieldValue::Text(text)
}

type I = Option<i64>;
type Y = Option<i32>;
type Str<'a> = Option<&'a str>;

#[allow(dead_code)]
pub fn estimate_market_value(age: I, ca: I, pa: I, w: I, e: Str<'_>, sy: Y) -> Option<(i64, i64)> {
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
    let head = pa.filter(|&p| p > ca && yw > 0.0);
    let head = head.map_or(0.0, |p| (p.clamp(ca, 200) - ca) as f64);
    let base = ((ca as f64 + head * yw).min(200.0) / 200.0).powf(6.2) * 200_000_000.0;
    let age_f = match age {
        None => 1.0,
        Some(a) if a <= 20 => 0.92,
        Some(21..=23) => 1.04,
        Some(24..=27) => 1.08,
        Some(28..=29) => 0.94,
        Some(a) => DECAY[((a - 30) as usize).min(7)],
    };
    let cf = match (e.and_then(parse_iso_year), sy) {
        (Some(end), Some(cur)) => CF[end.saturating_sub(cur).clamp(0, 5) as usize],
        _ => 1.0,
    };
    let est = base * age_f * cf;
    let mid = w.filter(|&w| w > 0).map_or(est, |w| {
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
#[allow(dead_code)]
pub fn estimate_market_value_midpoint(a: I, c: I, p: I, w: I, e: Str<'_>, y: Y) -> I {
    let (l, h) = estimate_market_value(a, c, p, w, e, y)?;
    Some(l + (h - l) / 2)
}
fn parse_iso_year(date: &str) -> Option<i32> {
    let b = date.trim().as_bytes();
    let ok = b.len() >= 4 && b[..4].iter().all(u8::is_ascii_digit);
    ok.then(|| std::str::from_utf8(&b[..4]).ok()?.parse().ok())?
}
#[allow(dead_code)]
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
#[allow(dead_code)]
pub fn condition_percent(json: &Value) -> Option<u8> {
    raw_pct(json, "raw_condition")
}
#[allow(dead_code)]
pub fn sharpness_percent(json: &Value) -> Option<u8> {
    raw_pct(json, "raw_match_sharpness")
}
#[allow(dead_code)]
pub fn reputation_summary(json: &Value) -> Vec<(&'static str, i64)> {
    let Some(rep) = json.get("reputation").and_then(Value::as_object) else {
        return Vec::new();
    };
    let ks = [("current", "Current"), ("home", "Home"), ("world", "World")];
    ks.into_iter()
        .filter_map(|(k, l)| Some((l, rep.get(k)?.as_i64()?)))
        .collect()
}
#[allow(dead_code)]
pub fn position_familiarity(json: &Value) -> Vec<(String, u8)> {
    let Some(pos) = json.get("positions").and_then(Value::as_object) else {
        return Vec::new();
    };
    let one = |(k, v): (&String, &Value)| {
        let r = u8::try_from(v.as_u64()?).ok().filter(|&r| r >= 10)?;
        let n = k.eq_ignore_ascii_case("stc").then(|| "ST".into());
        Some((n.unwrap_or_else(|| k.to_ascii_uppercase()), r))
    };
    let mut out: Vec<_> = pos.iter().filter_map(one).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}
#[allow(dead_code)]
pub fn clause_is_monetary(kind: &str) -> bool {
    const EXCL: &str = "percentage,percent,sell_on,profit,salary_drop,wage_drop,wage_rise,salary_rise,extension,years,match_highest_earner";
    let n = kind.trim().to_ascii_lowercase();
    let end = n.ends_with("_fee") || n.ends_with("_bonus");
    let keep = end || n.contains("release") || n.contains("seasonal_landmark");
    !n.is_empty() && n != "unknown" && keep && !EXCL.split(',').any(|s| n.contains(s))
}
#[allow(dead_code)]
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
    let mut it = MAP.split('|').filter_map(|p| p.split_once('='));
    if let Some((_, lbl)) = it.find(|&(k, _)| k == low) {
        return lbl.into();
    }
    match crate::labels::label(t) {
        f if f.is_empty() || f.eq_ignore_ascii_case("unknown") => fb(),
        f => f,
    }
}
fn clean_trait_items(items: &[Value]) -> (Vec<String>, usize) {
    let (mut named, mut seen, mut unmapped) = (Vec::new(), HashSet::new(), 0);
    for raw in items.iter().filter_map(Value::as_str).map(str::trim) {
        if raw.eq_ignore_ascii_case("unknown") {
            unmapped += 1;
        } else if !raw.is_empty() {
            let f = crate::labels::label(raw);
            if !f.is_empty() && seen.insert(f.to_ascii_lowercase()) {
                named.push(f);
            }
        }
    }
    (named, unmapped)
}
#[allow(dead_code)]
pub fn clean_traits(json: &Value) -> (Vec<String>, usize) {
    let arr = json.get("traits").and_then(Value::as_array);
    arr.map_or_default(|i| clean_trait_items(i))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SeasonLine {
    pub season: Option<i64>,
    pub club: Option<String>,
    pub kind: &'static str,
    pub appearances: Option<i64>,
    pub goals: Option<i64>,
    pub assists: Option<i64>,
    pub rating: Option<f64>,
}
fn parse_season(ix: usize, row: &str) -> Option<(usize, usize, SeasonLine)> {
    const KINDS: [&str; 5] = [
        "league",
        "cup",
        "continental",
        "international",
        "non_competitive",
    ];
    const LBLS: [&str; 5] = ["League", "Cup", "Continental", "International", "Friendly"];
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
    let line = SeasonLine {
        season: num("season_year"),
        club: txt("club_short_name").or_else(|| txt("club_name")),
        kind: LBLS.get(rank).copied().unwrap_or("Other"),
        appearances,
        goals: num("goals"),
        assists: num("assists"),
        rating: o.get("average_rating").and_then(Value::as_f64),
    };
    Some((rank, ix, line))
}
pub(crate) fn season_lines(rows: &[String]) -> Vec<SeasonLine> {
    let it = rows.iter().enumerate();
    let mut ls: Vec<_> = it.filter_map(|(i, r)| parse_season(i, r)).collect();
    let key = |a: &(usize, usize, SeasonLine)| (std::cmp::Reverse(a.2.season), a.0, a.1);
    ls.sort_by_key(key);
    ls.into_iter().map(|(_, _, l)| l).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn season_history_reads_newest_first_with_the_league_ahead_of_cups() {
        let rows = [
            r#"{"kind":"cup","season_year":2026,"club_name":"Sport Lisboa e Benfica","club_short_name":"Benfica","starts":2,"substitute_appearances":1,"goals":1,"assists":null,"average_rating":7.1}"#,
            r#"{"kind":"league","season_year":2026,"club_name":"Benfica","starts":30,"goals":12,"assists":4,"average_rating":7.35}"#,
            r#"{"kind":"league","season_year":2027,"club_name":"FC Porto","goals":0}"#,
            "not json",
        ]
        .map(String::from);
        let lines = season_lines(&rows);
        assert_eq!(lines.len(), 3);
        assert_eq!((lines[0].season, lines[0].kind), (Some(2027), "League"));
        assert_eq!(lines[0].appearances, None, "no starts is not zero games");
        assert_eq!((lines[1].season, lines[1].kind), (Some(2026), "League"));
        assert_eq!(lines[1].appearances, Some(30));
        assert_eq!(lines[2].kind, "Cup");
        assert_eq!(lines[2].club.as_deref(), Some("Benfica"));
        assert_eq!(lines[2].appearances, Some(3));
        assert_eq!(lines[2].assists, None);
        assert_eq!(lines[2].rating, Some(7.1));
    }

    #[test]
    fn all_fields_reads_as_words_and_marks_null_as_missing() {
        let object: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{"uid":7,"nation_id":null,"on_loan":false,"positions":["ST","AM (C)"],
                "contract":{"wage":1000,"end":null},
                "chain":[{"club_name":"Benfica"}],"traits":[]}"#,
        )
        .unwrap();
        let fields = profile_fields(&object);
        let line = |depth, label: &str, value| ProfileField {
            depth,
            label: label.into(),
            value,
        };
        let text = |value: &str| FieldValue::Text(value.into());
        assert_eq!(
            fields,
            [
                line(0, "UID", text("7")),
                line(0, "Nation ID", FieldValue::Missing),
                line(0, "On Loan", text("No")),
                line(0, "Positions", text("ST, AM (C)")),
                line(0, "Contract", FieldValue::Heading),
                line(1, "Wage", text("1000")),
                line(1, "End", FieldValue::Missing),
                line(0, "Chain · 1", FieldValue::Heading),
                line(1, "#1", FieldValue::Heading),
                line(2, "Club Name", text("Benfica")),
                line(0, "Traits", FieldValue::Missing),
            ]
        );
    }

    #[test]
    fn all_52_reader_attributes_belong_to_one_correct_group() {
        // Audit against the real FM27 decoder rather than an invented test attribute set.
        let reader = fm_core::layouts::fm27::PLAYER_RECORDS.attribute_field_order;
        let mut grouped = HashSet::new();
        for group in &ATTRIBUTE_GROUPS {
            for &key in group.keys {
                assert!(
                    grouped.insert(key),
                    "attribute {key} was assigned more than once"
                );
            }
        }
        assert_eq!(
            ATTRIBUTE_GROUPS
                .iter()
                .map(|group| group.keys.len())
                .sum::<usize>(),
            47
        );
        for &key in &HIDDEN_ATTRIBUTES {
            assert!(
                grouped.insert(key),
                "hidden attribute {key} is in a visible group"
            );
        }
        assert_eq!(grouped.len(), 52);
        assert_eq!(reader.len(), grouped.len());
        for &key in reader {
            assert!(
                grouped.contains(key),
                "reader field {key} is missing a category"
            );
        }
    }

    #[test]
    fn tabs_have_independent_scroll_ids_and_legible_labels() {
        let mut unique = HashSet::new();
        for tab in ProfileSection::ALL {
            assert!(!tab.label().is_empty());
            assert!(unique.insert(tab.scroller_id(false)));
        }
        assert_ne!(
            ProfileSection::Attributes.scroller_id(true),
            ProfileSection::Attributes.scroller_id(false)
        );
        assert_eq!(attribute_label("one_on_ones"), "One on Ones");
    }

    #[test]
    fn estimate_market_value_scales_with_ability_youth_headroom_age_contract_and_wage() {
        assert_eq!(
            estimate_market_value(Some(25), None, Some(160), Some(50_000), None, Some(2026)),
            None
        );
        assert_eq!(
            estimate_market_value(Some(25), Some(0), Some(160), None, None, Some(2026)),
            None
        );

        // Higher CA -> strictly higher value.
        let lower_ca = estimate_market_value_midpoint(
            Some(25),
            Some(120),
            Some(120),
            None,
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        let higher_ca = estimate_market_value_midpoint(
            Some(25),
            Some(160),
            Some(160),
            None,
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        assert!(
            higher_ca > lower_ca * 4,
            "CA 160 ({higher_ca}) >> CA 120 ({lower_ca})"
        );

        // Range invariants: low > 0, high > low, midpoint inside [low, high].
        let (low, high) = estimate_market_value(
            Some(22),
            Some(155),
            Some(178),
            Some(85_000),
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        let mid = estimate_market_value_midpoint(
            Some(22),
            Some(155),
            Some(178),
            Some(85_000),
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        assert!(low > 0 && high > low);
        assert!(mid >= low && mid <= high);

        // Youth PA headroom boosts valuation for age <= 23.
        let wonderkid = estimate_market_value_midpoint(
            Some(19),
            Some(120),
            Some(180),
            None,
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        let capped_youth = estimate_market_value_midpoint(
            Some(19),
            Some(120),
            Some(120),
            None,
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        assert!(
            wonderkid > capped_youth,
            "wonderkid ({wonderkid}) > capped youth ({capped_youth})"
        );

        // Age decay at 30+ reduces valuation relative to prime age.
        let prime = estimate_market_value_midpoint(
            Some(26),
            Some(150),
            Some(150),
            None,
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        let veteran = estimate_market_value_midpoint(
            Some(33),
            Some(150),
            Some(150),
            None,
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        assert!(
            prime > veteran * 2,
            "prime ({prime}) >> veteran ({veteran})"
        );

        // Shorter remaining contract discounts valuation.
        let expiring = estimate_market_value_midpoint(
            Some(25),
            Some(145),
            Some(145),
            None,
            Some("2027-06-30"),
            Some(2026),
        )
        .unwrap();
        let locked_in = estimate_market_value_midpoint(
            Some(25),
            Some(145),
            Some(145),
            None,
            Some("2031-06-30"),
            Some(2026),
        )
        .unwrap();
        assert!(
            locked_in > expiring,
            "long deal ({locked_in}) > expiring ({expiring})"
        );

        // Higher wage raises the estimated value.
        let low_wage = estimate_market_value_midpoint(
            Some(25),
            Some(140),
            Some(140),
            Some(5_000),
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        let high_wage = estimate_market_value_midpoint(
            Some(25),
            Some(140),
            Some(140),
            Some(180_000),
            Some("2029-06-30"),
            Some(2026),
        )
        .unwrap();
        assert!(
            high_wage > low_wage,
            "high wage ({high_wage}) > low wage ({low_wage})"
        );
    }

    #[test]
    fn potential_range_label_decodes_fm_dynamic_pa_brackets() {
        for (code, expected) in [
            (-10, "-10 (170–200)"),
            (-95, "-9.5 (160–190)"),
            (-9, "-9 (150–180)"),
            (-85, "-8.5 (140–170)"),
            (-8, "-8 (130–160)"),
            (-75, "-7.5 (120–150)"),
            (-7, "-7 (110–140)"),
            (-1, "-1 (0–20)"),
        ] {
            let record = json!({"ability": {"current": 100, "potential": null, "potential_range_code": code}});
            assert_eq!(potential_range_label(&record).as_deref(), Some(expected));
        }
        assert_eq!(
            potential_range_label(
                &json!({"ability": {"potential": 150, "potential_range_code": null}})
            ),
            None
        );
        assert_eq!(
            potential_range_label(&json!({"ability": {"potential_range_code": 0}})),
            None
        );
    }

    #[test]
    fn condition_and_sharpness_convert_raw_scale_to_percent() {
        let record = json!({"raw_condition": 9500, "raw_match_sharpness": 8760});
        assert_eq!(condition_percent(&record), Some(95));
        assert_eq!(sharpness_percent(&record), Some(88));

        assert_eq!(condition_percent(&json!({"raw_condition": 0})), Some(0));
        assert_eq!(
            condition_percent(&json!({"raw_condition": 10_000})),
            Some(100)
        );
        assert_eq!(
            condition_percent(&json!({"raw_condition": 12_500})),
            Some(100)
        );
        assert_eq!(condition_percent(&json!({})), None);
        assert_eq!(sharpness_percent(&json!({})), None);
    }

    #[test]
    fn reputation_summary_and_position_familiarity_extract_clean_entries() {
        let record = json!({
            "reputation": {"bucket": 5, "home": 7500, "current": 7200, "world": 6800},
            "positions": {"gk": 1, "dc": 10, "dm": 15, "mc": 20, "amc": 18, "stc": 16, "dl": 9}
        });
        assert_eq!(
            reputation_summary(&record),
            vec![("Current", 7200), ("Home", 7500), ("World", 6800)]
        );
        assert_eq!(
            position_familiarity(&record),
            vec![
                (String::from("MC"), 20),
                (String::from("AMC"), 18),
                (String::from("ST"), 16),
                (String::from("DM"), 15),
                (String::from("DC"), 10),
            ]
        );
    }

    #[test]
    fn clean_traits_filters_unknown_and_empty_and_deduplicates() {
        let record = json!({
            "traits": [
                "places_shots",
                "unknown",
                "",
                "   ",
                "cuts_inside_from_left_wing",
                "places_shots",
                "UNKNOWN"
            ]
        });
        let (named, unmapped) = clean_traits(&record);
        assert_eq!(
            named,
            vec![
                String::from("Places Shots"),
                String::from("Cuts Inside From Left Wing"),
            ]
        );
        assert_eq!(unmapped, 2);
        assert_eq!(clean_traits(&json!({})), (Vec::new(), 0));
    }

    #[test]
    fn clause_is_monetary_distinguishes_money_from_percentages_and_extensions() {
        for monetary in [
            "release_clause",
            "minimum_fee_release",
            "minimum_fee_release_foreign",
            "foreign_club_release",
            "relegation_release",
            "non_promotion_release",
            "appearance_fee",
            "unused_substitute_fee",
            "goal_bonus",
            "clean_sheet_bonus",
            "shutout_bonus",
            "team_of_year_bonus",
            "international_cap_bonus",
            "seasonal_landmark_combined_goals_and_assists",
        ] {
            assert!(
                clause_is_monetary(monetary),
                "expected monetary: {monetary}"
            );
        }
        for non_monetary in [
            "sell_on_fee",
            "sell_on_fee_percentage",
            "percentage_of_next_sale",
            "top_division_relegation_salary_drop",
            "relegation_wage_drop",
            "yearly_wage_rise",
            "optional_extension_by_club",
            "unknown",
            "",
        ] {
            assert!(
                !clause_is_monetary(non_monetary),
                "expected non-monetary: {non_monetary}"
            );
        }
    }

    #[test]
    fn clause_display_label_never_returns_literal_unknown() {
        assert_eq!(
            clause_display_label("minimum_fee_release", Some(0)),
            "Minimum Fee Release Clause"
        );
        assert_eq!(
            clause_display_label("top_division_relegation_salary_drop", Some(15)),
            "Relegation Wage Drop"
        );
        assert_eq!(
            clause_display_label("unknown", Some(42)),
            "Special Clause (#42)"
        );
        assert_eq!(clause_display_label("unknown", None), "Contract Clause");
        assert_eq!(clause_display_label("", Some(7)), "Special Clause (#7)");
        assert_eq!(clause_display_label("   ", None), "Contract Clause");
    }

    #[test]
    fn all_fields_formats_coded_fields_and_groups_contract_unknown_as_decoder_internals() {
        let object: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{
                "transfer_value_state":"placeholder",
                "traits":["places_shots","unknown"],
                "contract":{
                    "unknown":{"money_a":10,"e2":2},
                    "squad_status":"star_player",
                    "end_source":"player_record"
                }
            }"#,
        )
        .unwrap();
        let fields = profile_fields(&object);
        let line = |depth, label: &str, value| ProfileField {
            depth,
            label: label.into(),
            value,
        };
        let text = |value: &str| FieldValue::Text(value.into());
        assert_eq!(
            fields,
            [
                line(0, "Transfer Value State", text("Placeholder")),
                line(0, "Traits", text("Places Shots (+1 unmapped)")),
                line(0, "Contract", FieldValue::Heading),
                line(1, "Squad Status", text("Star Player")),
                line(1, "End Source", text("Player Record")),
                line(1, "Decoder internals", FieldValue::Heading),
                line(2, "Money A", text("10")),
                line(2, "E2", text("2")),
            ]
        );
    }
}
