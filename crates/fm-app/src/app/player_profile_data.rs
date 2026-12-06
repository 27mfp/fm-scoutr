//! The Football Manager player-profile taxonomy. Keep these names explicit: attributes that
//! happen to be adjacent in the save's byte layout do not belong to the same UI category.
//! The five hidden ratings are intentionally not counted as visible Mental/Physical ratings.

use std::collections::HashSet;

use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ProfileSection {
    #[default]
    Attributes,
    Info,
    Traits,
    Contract,
    History,
}

impl ProfileSection {
    pub const ALL: [Self; 5] = [
        Self::Attributes,
        Self::Info,
        Self::Traits,
        Self::Contract,
        Self::History,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Attributes => "Attributes",
            Self::Info => "Info",
            Self::Traits => "Traits",
            Self::Contract => "Contract",
            Self::History => "History",
        }
    }

    pub fn scroller_id(self, raw: bool) -> &'static str {
        if raw {
            return "player-profile-raw";
        }
        match self {
            Self::Attributes => "player-profile-attributes-scroll",
            Self::Info => "player-profile-info-scroll",
            Self::Traits => "player-profile-traits-scroll",
            Self::Contract => "player-profile-contract-scroll",
            Self::History => "player-profile-history-scroll",
        }
    }
}

pub(crate) struct AttributeGroup {
    pub label: &'static str,
    pub keys: &'static [&'static str],
}

pub(crate) const ATTRIBUTE_GROUPS: [AttributeGroup; 5] = [
    AttributeGroup {
        label: "Technical",
        keys: &[
            "crossing",
            "dribbling",
            "finishing",
            "first_touch",
            "heading",
            "long_shots",
            "marking",
            "passing",
            "tackling",
            "technique",
        ],
    },
    AttributeGroup {
        label: "Mental",
        keys: &[
            "aggression",
            "anticipation",
            "bravery",
            "composure",
            "concentration",
            "decisions",
            "determination",
            "flair",
            "leadership",
            "off_the_ball",
            "positioning",
            "teamwork",
            "vision",
            "work_rate",
        ],
    },
    AttributeGroup {
        label: "Physical",
        keys: &[
            "acceleration",
            "agility",
            "balance",
            "jumping_reach",
            "natural_fitness",
            "pace",
            "stamina",
            "strength",
        ],
    },
    AttributeGroup {
        label: "Goalkeeping",
        keys: &[
            "aerial_reach",
            "command_of_area",
            "communication",
            "eccentricity",
            "handling",
            "kicking",
            "one_on_ones",
            "punching",
            "reflexes",
            "rushing_out",
            "throwing",
        ],
    },
    AttributeGroup {
        label: "Set Pieces",
        keys: &[
            "corners",
            "free_kick_taking",
            "long_throws",
            "penalty_taking",
        ],
    },
];

pub(crate) const HIDDEN_ATTRIBUTES: [&str; 5] = [
    "consistency",
    "dirtiness",
    "important_matches",
    "injury_proneness",
    "versatility",
];

/// FM uses 'Long Shots' and 'Penalty Taking' in its archive; present these as named in the
/// game's newer attribute groups, without changing the stored identifiers.
pub(crate) fn attribute_label(key: &str) -> String {
    match key {
        "long_shots" => "Long Shots".into(),
        "penalty_taking" => "Penalty Taking".into(),
        "one_on_ones" => "One on Ones".into(),
        "rushing_out" => "Rushing Out".into(),
        _ => crate::labels::label(key),
    }
}

/// One line of the drawer's **All fields** view: a key written as words, at its nesting depth,
/// and its value as text. A group heading (a nested object, or a list of them) has no value; a
/// key the record holds as `null` has `None` and is drawn dimmed, so every archived key is still
/// listed without the word "null".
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

/// Every key of an archived record, in the record's order, for the All fields view.
pub(crate) fn profile_fields(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Vec<ProfileField> {
    let mut out = Vec::new();
    push_fields(object, 0, &mut out);
    out
}

const PROFILE_CODED_FIELDS: &[&str] = &[
    "squad_status",
    "transfer_value_state",
    "end_source",
    "traits",
];

fn push_fields(
    object: &serde_json::Map<String, serde_json::Value>,
    depth: usize,
    out: &mut Vec<ProfileField>,
) {
    let mut deferred_internals: Option<&serde_json::Map<String, serde_json::Value>> = None;
    for (key, value) in object {
        if key == "unknown"
            && let Value::Object(nested) = value
        {
            if !nested.is_empty() {
                deferred_internals = Some(nested);
            }
            continue;
        }
        let label = crate::labels::label(key);
        match value {
            Value::Object(nested) if !nested.is_empty() => {
                out.push(ProfileField {
                    depth,
                    label,
                    value: FieldValue::Heading,
                });
                push_fields(nested, depth + 1, out);
            }
            Value::Array(items) if items.iter().any(Value::is_object) => {
                out.push(ProfileField {
                    depth,
                    label: format!("{label} · {}", items.len()),
                    value: FieldValue::Heading,
                });
                for (index, item) in items.iter().enumerate() {
                    match item {
                        Value::Object(nested) => {
                            out.push(ProfileField {
                                depth: depth + 1,
                                label: format!("#{}", index + 1),
                                value: FieldValue::Heading,
                            });
                            push_fields(nested, depth + 2, out);
                        }
                        other => out.push(ProfileField {
                            depth: depth + 1,
                            label: format!("#{}", index + 1),
                            value: field_text(key, other),
                        }),
                    }
                }
            }
            other => out.push(ProfileField {
                depth,
                label,
                value: field_text(key, other),
            }),
        }
    }
    if let Some(internals) = deferred_internals {
        out.push(ProfileField {
            depth,
            label: String::from("Decoder internals"),
            value: FieldValue::Heading,
        });
        push_fields(internals, depth + 1, out);
    }
}

fn format_field_string(key: &str, text: &str) -> String {
    if PROFILE_CODED_FIELDS.contains(&key) {
        crate::labels::label(text)
    } else {
        crate::labels::value(key, text)
    }
}

fn field_text(key: &str, value: &serde_json::Value) -> FieldValue {
    let text = match value {
        Value::Null => return FieldValue::Missing,
        Value::Bool(true) => String::from("Yes"),
        Value::Bool(false) => String::from("No"),
        Value::String(text) if text.trim().is_empty() => return FieldValue::Missing,
        Value::String(text) => format_field_string(key, text),
        Value::Number(number) => number.to_string(),
        Value::Array(items) if items.is_empty() => return FieldValue::Missing,
        Value::Array(items) if key == "traits" => {
            let (named, unmapped) = clean_trait_items(items);
            match (named.is_empty(), unmapped) {
                (true, 0) => return FieldValue::Missing,
                (true, count) => format!("{count} unmapped"),
                (false, 0) => named.join(", "),
                (false, count) => format!("{} (+{count} unmapped)", named.join(", ")),
            }
        }
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => format_field_string(key, text),
                Value::Null => String::from("—"),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(_) => return FieldValue::Missing,
    };
    FieldValue::Text(text)
}

/// Deterministic, FM-realistic estimated market value range `(low, high)` in base currency units
/// (matching FM's `transfer_value` scale).
///
/// Accounts for current ability (CA), potential headroom for youth (`age <= 23`), age decay
/// (`age >= 30`), remaining contract duration (`contract_end` vs `save_year`), and weekly wage
/// signal when available. Returns `None` when `ca` is missing or non-positive.
#[allow(dead_code)]
pub fn estimate_market_value(
    age: Option<i64>,
    ca: Option<i64>,
    pa: Option<i64>,
    wage: Option<i64>,
    contract_end: Option<&str>,
    save_year: Option<i32>,
) -> Option<(i64, i64)> {
    let ca = ca?;
    if ca <= 0 {
        return None;
    }
    let ca_clamped = ca.clamp(1, 200) as f64;

    let youth_weight = match age {
        Some(a) if a <= 18 => 0.45,
        Some(19..=20) => 0.35,
        Some(21..=22) => 0.25,
        Some(23) => 0.15,
        _ => 0.0,
    };
    let headroom = match pa {
        Some(pa_val) if pa_val > ca && youth_weight > 0.0 => (pa_val.clamp(ca, 200) - ca) as f64,
        _ => 0.0,
    };
    let effective_ability = (ca_clamped + headroom * youth_weight).min(200.0);

    // Calibrated against FM transfer values: CA 100 ≈ 2.7M, CA 135 ≈ 17.5M,
    // CA 150 ≈ 33.6M, CA 165 ≈ 60.8M, CA 180 ≈ 104M, CA 200 ≈ 200M.
    let base_value = (effective_ability / 200.0).powf(6.2) * 200_000_000.0;

    let age_factor = match age {
        Some(a) if a <= 20 => 0.92,
        Some(21..=23) => 1.04,
        Some(24..=27) => 1.08,
        Some(28..=29) => 0.94,
        Some(30) => 0.78,
        Some(31) => 0.62,
        Some(32) => 0.48,
        Some(33) => 0.35,
        Some(34) => 0.24,
        Some(35) => 0.16,
        Some(36) => 0.11,
        Some(_) => 0.07,
        None => 1.0,
    };

    let contract_factor = match (contract_end.and_then(parse_iso_year), save_year) {
        (Some(end_year), Some(current_year)) => match end_year - current_year {
            ..=0 => 0.25,
            1 => 0.55,
            2 => 0.85,
            3 => 1.00,
            4 => 1.10,
            _ => 1.18,
        },
        _ => 1.0,
    };

    let ability_estimate = base_value * age_factor * contract_factor;

    let central = match wage {
        Some(weekly) if weekly > 0 => {
            let annual = weekly as f64 * 52.0;
            let wage_implied = (annual * 4.5 * age_factor.clamp(0.25, 1.1) * contract_factor)
                .clamp(ability_estimate * 0.25, ability_estimate * 2.5);
            ability_estimate * 0.75 + wage_implied * 0.25
        }
        _ => ability_estimate,
    };

    let spread = if headroom >= 20.0 { 0.22 } else { 0.18 };
    let raw_low = (central * (1.0 - spread)).max(1_000.0);
    let raw_high = (central * (1.0 + spread)).max(raw_low + 1_000.0);

    let low = round_fm_value(raw_low).max(1_000);
    let step = fm_value_step(raw_high);
    let high = round_fm_value(raw_high).max(low + step);
    Some((low, high))
}

/// Numeric midpoint of [`estimate_market_value`] for sorting in the Players table.
#[allow(dead_code)]
pub fn estimate_market_value_midpoint(
    age: Option<i64>,
    ca: Option<i64>,
    pa: Option<i64>,
    wage: Option<i64>,
    contract_end: Option<&str>,
    save_year: Option<i32>,
) -> Option<i64> {
    estimate_market_value(age, ca, pa, wage, contract_end, save_year)
        .map(|(low, high)| low + (high - low) / 2)
}

fn parse_iso_year(date: &str) -> Option<i32> {
    let trimmed = date.trim();
    if trimmed.len() < 4 {
        return None;
    }
    trimmed.get(0..4)?.parse::<i32>().ok()
}

fn fm_value_step(value: f64) -> i64 {
    if value >= 10_000_000.0 {
        500_000
    } else if value >= 1_000_000.0 {
        100_000
    } else if value >= 100_000.0 {
        10_000
    } else if value >= 10_000.0 {
        1_000
    } else {
        500
    }
}

fn round_fm_value(value: f64) -> i64 {
    let step = fm_value_step(value) as f64;
    ((value / step).round() * step) as i64
}

/// Human-readable label for a dynamic negative potential code in `ability.potential_range_code`.
#[allow(dead_code)]
pub fn potential_range_label(json: &Value) -> Option<String> {
    let code = json
        .get("ability")
        .and_then(Value::as_object)
        .and_then(|ability| ability.get("potential_range_code"))
        .and_then(Value::as_i64)?;
    if code >= 0 {
        return None;
    }
    let label = match code {
        -10 => "-10 (170–200)",
        -95 => "-9.5 (160–190)",
        -9 => "-9 (150–180)",
        -85 => "-8.5 (140–170)",
        -8 => "-8 (130–160)",
        -75 => "-7.5 (120–150)",
        -7 => "-7 (110–140)",
        -65 => "-6.5 (100–130)",
        -6 => "-6 (90–120)",
        -55 => "-5.5 (80–110)",
        -5 => "-5 (70–100)",
        -45 => "-4.5 (60–90)",
        -4 => "-4 (50–80)",
        -35 => "-3.5 (40–70)",
        -3 => "-3 (30–60)",
        -25 => "-2.5 (20–50)",
        -2 => "-2 (10–40)",
        -15 => "-1.5 (0–30)",
        -1 => "-1 (0–20)",
        other => return Some(other.to_string()),
    };
    Some(String::from(label))
}

fn raw_ten_thousand_percent(json: &Value, key: &str) -> Option<u8> {
    let raw = json.get(key).and_then(Value::as_i64)?;
    if raw < 0 {
        return None;
    }
    let clamped = (raw as u64).min(10_000);
    Some(((clamped + 50) / 100) as u8)
}

/// Convert `raw_condition` (`0..=10000`) to `0..=100` percent.
#[allow(dead_code)]
pub fn condition_percent(json: &Value) -> Option<u8> {
    raw_ten_thousand_percent(json, "raw_condition")
}

/// Convert `raw_match_sharpness` (`0..=10000`) to `0..=100` percent.
#[allow(dead_code)]
pub fn sharpness_percent(json: &Value) -> Option<u8> {
    raw_ten_thousand_percent(json, "raw_match_sharpness")
}

/// Extract `(label, value)` reputation entries for `current`, `home`, and `world`.
#[allow(dead_code)]
pub fn reputation_summary(json: &Value) -> Vec<(&'static str, i64)> {
    let Some(reputation) = json.get("reputation").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(3);
    for (key, label) in [("current", "Current"), ("home", "Home"), ("world", "World")] {
        if let Some(value) = reputation.get(key).and_then(Value::as_i64) {
            out.push((label, value));
        }
    }
    out
}

/// Extract position familiarity ratings (`>= 10`), sorted descending, formatted as uppercase FM
/// position codes (`ST`, `AMC`, `AML`, `MC`, `DC`, `GK`, etc.).
#[allow(dead_code)]
pub fn position_familiarity(json: &Value) -> Vec<(String, u8)> {
    let Some(positions) = json.get("positions").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out: Vec<(String, u8)> = positions
        .iter()
        .filter_map(|(key, value)| {
            let rating = value.as_u64().and_then(|v| u8::try_from(v).ok())?;
            if rating < 10 {
                return None;
            }
            let code = if key.eq_ignore_ascii_case("stc") {
                String::from("ST")
            } else {
                key.to_ascii_uppercase()
            };
            Some((code, rating))
        })
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// Whether a contract clause's numeric value represents a monetary amount rather than a
/// percentage, duration in years, or unmapped raw parameter.
#[allow(dead_code)]
pub fn clause_is_monetary(kind: &str) -> bool {
    let normalized = kind.trim().to_ascii_lowercase();
    if normalized.is_empty() || normalized == "unknown" {
        return false;
    }
    for non_monetary in [
        "percentage",
        "percent",
        "sell_on",
        "profit",
        "salary_drop",
        "wage_drop",
        "wage_rise",
        "salary_rise",
        "extension",
        "years",
        "match_highest_earner",
    ] {
        if normalized.contains(non_monetary) {
            return false;
        }
    }
    normalized.contains("release")
        || normalized.ends_with("_fee")
        || normalized.ends_with("_bonus")
        || normalized.contains("seasonal_landmark")
}

/// Clean human-readable label for a contract clause. Never returns literal `"Unknown"`.
#[allow(dead_code)]
pub fn clause_display_label(kind: &str, kind_code: Option<u64>) -> String {
    let trimmed = kind.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
        return match kind_code {
            Some(code) => format!("Special Clause (#{code})"),
            None => String::from("Contract Clause"),
        };
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "minimum_fee_release" | "release_clause" => String::from("Minimum Fee Release Clause"),
        "minimum_fee_release_foreign" | "foreign_club_release" => {
            String::from("Foreign Club Release Clause")
        }
        "minimum_fee_release_domestic" => String::from("Domestic Club Release Clause"),
        "minimum_fee_release_domestic_higher_division" => {
            String::from("Higher Division Release Clause")
        }
        "relegation_release" => String::from("Relegation Release Clause"),
        "non_promotion_release" => String::from("Non-Promotion Release Clause"),
        "top_division_relegation_salary_drop" => String::from("Relegation Wage Drop"),
        "optional_extension_by_club" => String::from("Optional Club Extension"),
        "appearance_fee" => String::from("Appearance Fee"),
        "shutout_bonus" | "clean_sheet_bonus" => String::from("Clean Sheet Bonus"),
        "international_cap_bonus" => String::from("International Cap Bonus"),
        "unused_substitute_fee" => String::from("Unused Substitute Fee"),
        "seasonal_landmark_combined_goals_and_assists" => {
            String::from("Goals & Assists Landmark Bonus")
        }
        _ => {
            let formatted = crate::labels::label(trimmed);
            if formatted.is_empty() || formatted.eq_ignore_ascii_case("unknown") {
                match kind_code {
                    Some(code) => format!("Special Clause (#{code})"),
                    None => String::from("Contract Clause"),
                }
            } else {
                formatted
            }
        }
    }
}

fn clean_trait_items(items: &[Value]) -> (Vec<String>, usize) {
    let mut named = Vec::new();
    let mut seen = HashSet::new();
    let mut unmapped = 0;
    for item in items {
        let Some(raw) = item.as_str() else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("unknown") {
            unmapped += 1;
            continue;
        }
        let formatted = crate::labels::label(trimmed);
        if !formatted.is_empty() && seen.insert(formatted.to_ascii_lowercase()) {
            named.push(formatted);
        }
    }
    (named, unmapped)
}

/// Extract cleaned, deduplicated player traits along with the count of unmapped `"unknown"` bits.
#[allow(dead_code)]
pub fn clean_traits(json: &Value) -> (Vec<String>, usize) {
    json.get("traits")
        .and_then(Value::as_array)
        .map(|items| clean_trait_items(items))
        .unwrap_or_default()
}

/// One line of a player's season history: a season, a club and a kind of competition.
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

/// The kinds of competition the reader writes, in the order a season lists them, with the word
/// the drawer shows for each.
const SEASON_KINDS: [(&str, &str); 5] = [
    ("league", "League"),
    ("cup", "Cup"),
    ("continental", "Continental"),
    ("international", "International"),
    ("non_competitive", "Friendly"),
];

/// Read the archived history rows: newest season first and, inside a season, league before
/// cups, continental and international games and friendlies. A row that is not a JSON object
/// is skipped; a field it does not carry is `None`, never zero.
pub(crate) fn season_lines(rows: &[String]) -> Vec<SeasonLine> {
    let mut lines: Vec<(usize, usize, SeasonLine)> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| {
            let serde_json::Value::Object(object) = serde_json::from_str(row).ok()? else {
                return None;
            };
            let number = |key: &str| object.get(key).and_then(serde_json::Value::as_i64);
            let kind = object
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let rank = SEASON_KINDS
                .iter()
                .position(|(key, _)| *key == kind)
                .unwrap_or(SEASON_KINDS.len());
            let text = |key: &str| {
                object
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                    .map(str::to_owned)
            };
            let appearances = match (number("starts"), number("substitute_appearances")) {
                (None, None) => None,
                (starts, subs) => Some(starts.unwrap_or(0) + subs.unwrap_or(0)),
            };
            Some((
                rank,
                index,
                SeasonLine {
                    season: number("season_year"),
                    club: text("club_short_name").or_else(|| text("club_name")),
                    kind: SEASON_KINDS.get(rank).map_or("Other", |(_, label)| label),
                    appearances,
                    goals: number("goals"),
                    assists: number("assists"),
                    rating: object
                        .get("average_rating")
                        .and_then(serde_json::Value::as_f64),
                },
            ))
        })
        .collect();
    lines.sort_by(|a, b| {
        b.2.season
            .cmp(&a.2.season)
            .then(a.0.cmp(&b.0))
            .then(a.1.cmp(&b.1))
    });
    lines.into_iter().map(|(_, _, line)| line).collect()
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
