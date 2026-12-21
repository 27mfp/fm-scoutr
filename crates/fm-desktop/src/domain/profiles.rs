//! Pure-Rust parsers for Club and Staff archived JSON profiles.

use serde_json::{Map, Value};

use super::labels;
use super::nations;
use super::preferences::{Preferences, group_thousands};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileFieldItem {
    pub label: String,
    pub value: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileGroupItem {
    pub title: String,
    pub fields: Vec<ProfileFieldItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClubSummaryParsed {
    pub name: String,
    pub short_name: Option<String>,
    pub unique_id: Option<i64>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubStaffRowParsed {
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StaffProfileParsed {
    pub name: String,
    pub unique_id: Option<i64>,
    pub job: Option<String>,
    pub club_name: Option<String>,
    pub club_uid: Option<i64>,
    pub nation: Option<String>,
    pub wage: Option<String>,
    pub contract_end: Option<String>,
    pub ca: Option<i64>,
    pub pa: Option<i64>,
    pub age: Option<i64>,
    pub groups: Vec<ProfileGroupItem>,
}

fn has_key(keys: &str, key: &str) -> bool {
    keys.split(' ').any(|k| k == key)
}

fn s_of<'a>(v: &'a Value, keys: &str) -> Option<&'a str> {
    keys.split(' ')
        .find_map(|k| v[k].as_str().filter(|s| !s.is_empty()))
}

fn i_of(v: &Value, keys: &str) -> Option<i64> {
    keys.split(' ').find_map(|k| v[k].as_i64())
}

fn should_skip_key(key: &str, parent: &Map<String, Value>) -> bool {
    has_key(
        "unknown team_id team_slot listed_club_uid in_club_lists list_indexes potential_range_code",
        key,
    ) || key.strip_suffix("_code").is_some_and(|b| {
        has_key("gender corporate_facilities kind job", b) && parent.contains_key(b)
    })
}

fn resolve_nation(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => n.as_i64().map(|id| nations::label(Some(id)).text),
        _ => None,
    }
}

pub fn format_coded(key: &str, raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return "—".into();
    }
    match key {
        "gender" if t.eq_ignore_ascii_case("men") => "Men's".into(),
        "gender" if t.eq_ignore_ascii_case("women") => "Women's".into(),
        "gender" | "corporate_facilities" if t.eq_ignore_ascii_case("unknown") => {
            "Unspecified".into()
        }
        "gender" | "corporate_facilities" => labels::label(t),
        "job" | "kind" if t.eq_ignore_ascii_case("unknown") => "Other".into(),
        "job" | "kind" => labels::value(key, t),
        _ => labels::value(key, raw),
    }
}

fn field_with(key: &str, prefix: &str, value: &Value, prefs: &Preferences) -> ProfileFieldItem {
    const PITCH: &str = "pitch_length_dm pitch_width_dm pitch_min_length_dm pitch_min_width_dm pitch_max_length_dm pitch_max_width_dm";
    const SIGNED: &str = "balance transfer_budget_allocated transfer_budget_remaining income_excluding_transfers net_transfers wage_bill net expenditure_excluding_transfers total_income total_expenditure";
    const DATES: &str =
        "start end month built_date rebuilt_date birth_date contract_start contract_end";
    const CAPS: &str =
        "capacity total_capacity seated_capacity seating_capacity expansion_capacity";
    let base = match key {
        k if has_key(PITCH, k) => format!("Pitch {}", k[6..k.len() - 3].replace('_', " ")),
        "nation_id" if value.is_string() => "Nation".into(),
        "fa_nation_id" if value.is_string() => "FA Nation".into(),
        k => labels::label(
            k.strip_suffix("_dm")
                .filter(|_| value.is_number())
                .unwrap_or(k),
        ),
    };
    let label = format!("{prefix}{base}");
    if matches!(key, "nation_id" | "fa_nation_id") && !value.is_string() {
        let n = nations::label(value.as_i64());
        return ProfileFieldItem {
            label,
            value: n.text,
            note: (!n.note.is_empty()).then(|| n.note.to_owned()),
        };
    }
    let val = if value.is_null() {
        "—".into()
    } else if let Some(n) = value.as_i64() {
        if has_key(SIGNED, key) {
            prefs.signed_money(n)
        } else if has_key("total_value annual_value", key) {
            prefs.money(n)
        } else if has_key("wage wage_budget_weekly wage_payroll_weekly", key) {
            prefs.wage(n)
        } else if key.ends_with("_dm") {
            format!("{:.1} m", n as f64 / 10.0)
        } else if has_key(CAPS, key) {
            group_thousands(n)
        } else {
            n.to_string()
        }
    } else if key.ends_with("_dm")
        && let Some(dm) = value.as_f64()
    {
        format!("{:.1} m", dm / 10.0)
    } else if let Some(s) = value.as_str() {
        if has_key(DATES, key) {
            let t = s.trim();
            if t.is_empty() {
                "—".into()
            } else {
                prefs.game_date_text(t)
            }
        } else {
            format_coded(key, s)
        }
    } else if let Some(b) = value.as_bool() {
        if b { "Yes" } else { "No" }.into()
    } else if let Some(items) = value.as_array() {
        let j: Vec<String> = items
            .iter()
            .filter(|i| !i.is_null())
            .map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned))
            .filter(|s| !s.trim().is_empty())
            .collect();
        if j.is_empty() {
            "—".into()
        } else {
            j.join(", ")
        }
    } else {
        value.to_string()
    };
    ProfileFieldItem {
        label,
        value: val,
        note: None,
    }
}

fn flatten_club(
    value: &Value,
    prefix: &str,
    fields: &mut Vec<ProfileFieldItem>,
    prefs: &Preferences,
) {
    match value {
        Value::Object(obj) => {
            for (k, v) in obj {
                if should_skip_key(k, obj) {
                    continue;
                }
                if v.is_object() || v.as_array().is_some_and(|a| a.iter().any(Value::is_object)) {
                    flatten_club(
                        v,
                        &format!("{prefix}{} · ", labels::label(k)),
                        fields,
                        prefs,
                    );
                } else {
                    fields.push(field_with(k, prefix, v, prefs));
                }
            }
        }
        Value::Array(rows) if !rows.is_empty() => {
            for (i, row) in rows.iter().enumerate() {
                flatten_club(row, &format!("{prefix}{} · ", i + 1), fields, prefs);
            }
        }
        Value::Null | Value::Array(_) => {
            fields.push(ProfileFieldItem {
                label: "Records".into(),
                value: if value.is_null() {
                    "Not imported in this snapshot".into()
                } else {
                    "None recorded".into()
                },
                note: None,
            });
        }
        _ => {}
    }
}

pub fn parse_club_profile(
    json: &str,
    prefs: &Preferences,
) -> Result<
    (
        ClubSummaryParsed,
        Vec<ClubStaffRowParsed>,
        Vec<ProfileGroupItem>,
    ),
    String,
> {
    let Value::Object(sections) = serde_json::from_str::<Value>(json)
        .map_err(|e| format!("Invalid club profile JSON: {e}"))?
    else {
        return Err("Archived club profile is not a JSON object.".into());
    };
    let staff: Vec<ClubStaffRowParsed> = sections
        .get("staff")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter(|v| v.is_object())
                .map(|r| ClubStaffRowParsed {
                    uid: r["uid"].as_i64(),
                    unique_id: r["unique_id"].as_i64(),
                    name: s_of(r, "name full_name").unwrap_or("Unnamed").into(),
                    job: r["job"]
                        .as_str()
                        .map_or_else(|| "Other".into(), |j| format_coded("job", j)),
                    age: r["age"].as_i64(),
                    ca: r["ability"]["current"].as_i64(),
                    pa: r["ability"]["potential"].as_i64(),
                    wage: r["wage"].as_i64().map(|n| prefs.wage(n)),
                    contract_end: s_of(r, "contract_end").map(|d| prefs.game_date_text(d)),
                })
                .collect()
        })
        .unwrap_or_default();

    let club = sections.get("club").unwrap_or(&Value::Null);
    let fin = sections
        .get("finances")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .filter(|v| v.is_object())
                .max_by_key(|v| v["month"].as_str().unwrap_or(""))
        })
        .unwrap_or(&Value::Null);
    let stad = sections
        .get("stadiums")
        .and_then(Value::as_array)
        .and_then(|r| r.iter().find(|v| v.is_object()))
        .unwrap_or(&Value::Null);

    let summary = ClubSummaryParsed {
        name: s_of(club, "name").unwrap_or("Unknown Club").into(),
        short_name: s_of(club, "short_name").map(str::to_owned),
        unique_id: club["unique_id"].as_i64(),
        nation: resolve_nation(club.get("nation_id")),
        reputation: i_of(club, "reputation"),
        gender: club["gender"].as_str().map(|g| format_coded("gender", g)),
        latest_balance: i_of(fin, "balance").map(|n| prefs.signed_money(n)),
        transfer_budget: i_of(fin, "transfer_budget_remaining transfer_budget_allocated")
            .map(|n| prefs.signed_money(n)),
        wage_budget: i_of(fin, "wage_budget_weekly").map(|n| prefs.wage(n)),
        stadium_name: s_of(stad, "name").map(str::to_owned),
        stadium_capacity: i_of(
            stad,
            "total_capacity capacity seated_capacity seating_capacity",
        )
        .map(group_thousands),
        staff_count: staff.len(),
    };

    let groups = sections
        .iter()
        .filter(|(k, _)| !should_skip_key(k, &sections))
        .map(|(k, v)| {
            let mut fields = Vec::new();
            flatten_club(v, "", &mut fields, prefs);
            ProfileGroupItem {
                title: labels::label(k),
                fields,
            }
        })
        .collect();

    Ok((summary, staff, groups))
}

fn flatten_staff(
    obj: &Map<String, Value>,
    prefix: &str,
    prefs: &Preferences,
) -> Vec<ProfileFieldItem> {
    let mut fields = Vec::new();
    for (k, v) in obj {
        if should_skip_key(k, obj) {
            continue;
        }
        match v {
            Value::Object(inner) => fields.extend(flatten_staff(
                inner,
                &format!("{prefix}{} · ", labels::label(k)),
                prefs,
            )),
            _ => fields.push(field_with(k, prefix, v, prefs)),
        }
    }
    fields
}

pub fn parse_staff_profile(json: &str, prefs: &Preferences) -> Result<StaffProfileParsed, String> {
    let Value::Object(obj) = serde_json::from_str::<Value>(json)
        .map_err(|e| format!("Invalid staff profile JSON: {e}"))?
    else {
        return Err("Archived staff profile is not a JSON object.".into());
    };
    let v = Value::Object(obj.clone());
    let s = |k: &str| v[k].as_str().filter(|s| !s.is_empty());
    const ID: &str = "uid unique_id is_human_manager name first_name last_name common_name full_name legal_name birth_date age nation_id";
    let (mut id, mut work, mut contract, mut nested) = (vec![], vec![], vec![], vec![]);
    for (k, val) in &obj {
        if should_skip_key(k, &obj) {
            continue;
        }
        match val {
            Value::Object(inner) => nested.push(ProfileGroupItem {
                title: labels::label(k),
                fields: flatten_staff(inner, "", prefs),
            }),
            _ if has_key(ID, k) => id.push(field_with(k, "", val, prefs)),
            _ if has_key("has_contract wage contract_start contract_end", k) => {
                contract.push(field_with(k, "", val, prefs))
            }
            _ => work.push(field_with(k, "", val, prefs)),
        }
    }
    let groups = [
        ("Person", id),
        ("Club and job", work),
        ("Contract", contract),
    ]
    .into_iter()
    .map(|(t, fields)| ProfileGroupItem {
        title: t.into(),
        fields,
    })
    .chain(nested)
    .filter(|g| !g.fields.is_empty())
    .collect();

    Ok(StaffProfileParsed {
        name: s("name").unwrap_or("Unnamed").into(),
        unique_id: v["unique_id"].as_i64(),
        job: v["job"].as_str().map(|r| format_coded("job", r)),
        club_name: s("club_name").map(str::to_owned),
        club_uid: v["club_uid"].as_i64(),
        nation: resolve_nation(v.get("nation_id")),
        wage: v["wage"].as_i64().map(|a| prefs.wage(a)),
        contract_end: s("contract_end").map(|d| prefs.game_date_text(d)),
        ca: v["ability"]["current"].as_i64(),
        pa: v["ability"]["potential"].as_i64(),
        age: v["age"].as_i64(),
        groups,
    })
}
