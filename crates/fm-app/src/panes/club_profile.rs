//! Read-only club profile assembled from archived records in one snapshot.
pub use super::staff_profile::{Detail, Field, Group};
use super::staff_profile::{field_with, format_coded, resolve_nation, should_skip_key};
use crate::i18n;
use crate::preferences::Preferences;
use serde_json::{Map, Value};

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClubSummary {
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
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubStaffItem {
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
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClubProfile {
    pub save_id: i64,
    pub uid: i64,
    pub name: String,
    pub summary: Option<ClubSummary>,
    pub staff_roster: Vec<ClubStaffItem>,
    pub detail: Detail,
    raw_json: Option<String>,
}
fn s_of<'a>(v: &'a Value, keys: &str) -> Option<&'a str> {
    keys.split(' ')
        .find_map(|k| v[k].as_str().filter(|s| !s.is_empty()))
}
fn i_of(v: &Value, keys: &str) -> Option<i64> {
    keys.split(' ').find_map(|k| v[k].as_i64())
}

impl ClubProfile {
    pub fn opening(save_id: i64, uid: i64, name: String) -> Self {
        Self {
            save_id,
            uid,
            name,
            ..Self::default()
        }
    }
    #[cfg(test)]
    pub fn finish(&mut self, save_id: i64, uid: i64, res: Result<Option<String>, String>) -> bool {
        self.finish_formatted(save_id, uid, res, &Preferences::default())
    }
    #[allow(dead_code)]
    pub fn format_with(&mut self, prefs: &Preferences) {
        if self.raw_json.is_some() {
            self.apply_preferences(prefs);
        }
    }

    pub fn finish_formatted(
        &mut self,
        save_id: i64,
        uid: i64,
        res: Result<Option<String>, String>,
        prefs: &Preferences,
    ) -> bool {
        if (self.save_id, self.uid) != (save_id, uid) || self.detail != Detail::Loading {
            return false;
        }
        match res {
            Ok(Some(json)) => {
                self.raw_json = Some(json);
                self.apply_preferences(prefs);
            }
            Ok(None) => {
                self.detail = Detail::Failed(
                    i18n::tr(
                        prefs.language,
                        "This club is no longer in the imported snapshot.",
                    )
                    .into(),
                )
            }
            Err(e) => self.detail = Detail::Failed(e),
        }
        true
    }
    fn apply_preferences(&mut self, prefs: &Preferences) {
        let Some(json) = self.raw_json.as_deref() else {
            return;
        };
        let Ok(Value::Object(sections)) = serde_json::from_str::<Value>(json) else {
            (self.summary, self.detail) = (
                None,
                Detail::Failed(
                    i18n::tr(prefs.language, "The archived club profile is unreadable.").into(),
                ),
            );
            self.staff_roster.clear();
            return;
        };
        let roster = extract_staff(&sections, prefs);
        self.summary = Some(extract_summary(&sections, &self.name, roster.len(), prefs));
        self.staff_roster = roster;
        self.detail = Detail::Ready(
            sections
                .iter()
                .filter(|(k, _)| !should_skip_key(k, &sections))
                .map(|(k, v)| {
                    let mut fields = Vec::new();
                    flatten(v, "", &mut fields, prefs);
                    Group {
                        title: crate::labels::label(k),
                        fields,
                    }
                })
                .collect(),
        );
    }
}

fn extract_summary(
    sec: &Map<String, Value>,
    fallback: &str,
    staff_count: usize,
    prefs: &Preferences,
) -> ClubSummary {
    let club = sec.get("club").unwrap_or(&Value::Null);
    let fin = sec
        .get("finances")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .filter(|v| v.is_object())
                .max_by_key(|v| v["month"].as_str().unwrap_or(""))
        })
        .unwrap_or(&Value::Null);
    let stad = sec
        .get("stadiums")
        .and_then(Value::as_array)
        .and_then(|r| r.iter().find(|v| v.is_object()))
        .unwrap_or(&Value::Null);
    ClubSummary {
        name: s_of(club, "name").unwrap_or(fallback).into(),
        short_name: s_of(club, "short_name").map(str::to_owned),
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
        .map(crate::preferences::group_thousands),
        staff_count,
    }
}

fn extract_staff(sec: &Map<String, Value>, prefs: &Preferences) -> Vec<ClubStaffItem> {
    let Some(rows) = sec.get("staff").and_then(Value::as_array) else {
        return vec![];
    };
    rows.iter()
        .filter(|v| v.is_object())
        .map(|r| ClubStaffItem {
            uid: r["uid"].as_i64(),
            unique_id: r["unique_id"].as_i64(),
            name: s_of(r, "name full_name")
                .unwrap_or(i18n::tr(prefs.language, "Unnamed"))
                .into(),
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
}

fn flatten(value: &Value, prefix: &str, fields: &mut Vec<Field>, prefs: &Preferences) {
    match value {
        Value::Object(obj) => {
            for (k, v) in obj {
                if should_skip_key(k, obj) {
                    continue;
                }
                if v.is_object() || v.as_array().is_some_and(|a| a.iter().any(Value::is_object)) {
                    flatten(
                        v,
                        &format!("{prefix}{} · ", crate::labels::label(k)),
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
                flatten(row, &format!("{prefix}{} · ", i + 1), fields, prefs);
            }
        }
        Value::Null | Value::Array(_) => {
            let v = if value.is_null() {
                i18n::tr(prefs.language, "Not imported in this snapshot")
            } else {
                i18n::tr(prefs.language, "None recorded")
            };
            fields.push(Field {
                label: i18n::tr(prefs.language, "Records").into(),
                value: v.into(),
                note: None,
            });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{DateStyle, WagePeriod};

    #[test]
    fn a_profile_keeps_missing_tables_distinct_and_refuses_late_reads() {
        let mut profile = ClubProfile::opening(1, 7, "Zeta".into());
        assert!(!profile.finish(2, 7, Ok(None)));
        assert!(!profile.finish(1, 8, Ok(None)));
        assert!(profile.finish(1, 7, Ok(Some(r#"{"club":{"uid":7,"name":"Zeta","nation_id":42},"finances":null,"stadiums":[],"staff":[{"name":"Ana","ability":{"current":120}}]}"#.into()))));
        let Detail::Ready(groups) = &profile.detail else {
            panic!("expected fields");
        };
        let fields = |title: &str| {
            &groups
                .iter()
                .find(|g| g.title.eq_ignore_ascii_case(title))
                .unwrap()
                .fields
        };
        assert_eq!(fields("Finances")[0].value, "Not imported in this snapshot");
        assert_eq!(fields("Stadiums")[0].value, "None recorded");
        assert!(fields("Staff").iter().any(|f| f.value == "120"));
        assert!(!profile.finish(1, 7, Err("late".into())));
    }

    #[test]
    fn formats_club_sections_extracts_summary_and_strips_unknown_and_null_affiliates() {
        let json = r#"{
            "club": {
                "uid": 7,
                "name": "SL Benfica",
                "short_name": "Benfica",
                "nation_id": "Portugal",
                "reputation": 8450,
                "gender": "men",
                "gender_code": 0
            },
            "finances": [
                {
                    "month": "2026-06-01",
                    "balance": 10000000,
                    "transfer_budget_allocated": 5000000,
                    "transfer_budget_remaining": 4000000,
                    "wage_budget_weekly": 900000,
                    "wage_payroll_weekly": 800000,
                    "net": -250000
                },
                {
                    "month": "2026-07-01",
                    "balance": 15250000,
                    "transfer_budget_allocated": 20000000,
                    "transfer_budget_remaining": 18500000,
                    "wage_budget_weekly": 1200000,
                    "wage_payroll_weekly": 950000,
                    "net": 5250000
                }
            ],
            "facilities": [
                {
                    "corporate_facilities": "fairly_basic",
                    "corporate_facilities_code": 4
                }
            ],
            "stadiums": [
                {
                    "name": "Estádio da Luz",
                    "total_capacity": 65000,
                    "seated_capacity": 64642,
                    "expansion_capacity": 70000,
                    "pitch_length_dm": 1050,
                    "pitch_width_dm": 680,
                    "built_date": "2003-10-25",
                    "rebuilt_date": null,
                    "unknown": {"u17": 64642, "flags_156": 9}
                }
            ],
            "sponsorships": [
                {
                    "kind": "unknown",
                    "kind_code": 12,
                    "start": "2025-07-01",
                    "end": "2030-06-30",
                    "total_value": 50000000,
                    "annual_value": 10000000,
                    "unknown": {"flag10": 1}
                }
            ],
            "affiliates": [
                {
                    "group_index": 0,
                    "club_uids": [7, null, 42],
                    "club_names": ["SL Benfica", null, "Estoril"]
                }
            ],
            "staff": [
                {
                    "uid": 101,
                    "unique_id": 9001,
                    "name": "Roger Schmidt",
                    "job": "manager",
                    "job_code": 16,
                    "age": 59,
                    "wage": 45000,
                    "contract_end": "2027-06-30",
                    "ability": {"current": 152, "potential": 160, "potential_range_code": null},
                    "unknown": {"b1": 7}
                }
            ]
        }"#;

        let prefs = Preferences {
            currency_code: String::from("€"),
            wage_period: WagePeriod::Weekly,
            date_style: DateStyle::European,
            ..Preferences::default()
        };
        let mut profile = ClubProfile::opening(1, 7, String::from("SL Benfica"));
        assert!(profile.finish_formatted(1, 7, Ok(Some(String::from(json))), &prefs));

        let summary = profile.summary.as_ref().expect("club summary");
        assert_eq!(summary.name, "SL Benfica");
        assert_eq!(summary.short_name.as_deref(), Some("Benfica"));
        assert_eq!(summary.nation.as_deref(), Some("Portugal"));
        assert_eq!(summary.reputation, Some(8450));
        assert_eq!(summary.gender.as_deref(), Some("Men's"));
        assert_eq!(summary.latest_balance.as_deref(), Some("€15,250,000"));
        assert_eq!(summary.transfer_budget.as_deref(), Some("€18,500,000"));
        assert_eq!(summary.wage_budget.as_deref(), Some("€1,200,000/wk"));
        assert_eq!(summary.stadium_name.as_deref(), Some("Estádio da Luz"));
        assert_eq!(summary.stadium_capacity.as_deref(), Some("65,000"));
        assert_eq!(summary.staff_count, 1);

        assert_eq!(profile.staff_roster.len(), 1);
        let staff = &profile.staff_roster[0];
        assert_eq!(staff.uid, Some(101));
        assert_eq!(staff.unique_id, Some(9001));
        assert_eq!(staff.name, "Roger Schmidt");
        assert_eq!(staff.job, "Manager");
        assert_eq!(staff.age, Some(59));
        assert_eq!(staff.ca, Some(152));
        assert_eq!(staff.pa, Some(160));
        assert_eq!(staff.wage.as_deref(), Some("€45,000/wk"));
        assert_eq!(staff.contract_end.as_deref(), Some("30/06/2027"));

        let Detail::Ready(groups) = &profile.detail else {
            panic!("expected ready detail");
        };
        let all_fields: Vec<&Field> = groups.iter().flat_map(|g| g.fields.iter()).collect();
        for field in &all_fields {
            assert!(
                !field.label.to_lowercase().contains("unknown"),
                "unexpected unknown field: {field:?}"
            );
            assert!(
                !field.label.ends_with("Code"),
                "redundant code field leaked: {field:?}"
            );
            assert!(
                !field.value.contains("null"),
                "null leaked into formatted value: {field:?}"
            );
        }

        let find = |group_title: &str, label_suffix: &str| {
            groups
                .iter()
                .find(|g| g.title.eq_ignore_ascii_case(group_title))
                .and_then(|g| {
                    g.fields
                        .iter()
                        .find(|f| f.label.ends_with(label_suffix))
                        .map(|f| f.value.as_str())
                })
        };

        assert_eq!(find("Club", "Gender"), Some("Men's"));
        assert_eq!(
            find("Facilities", "Corporate Facilities"),
            Some("Fairly Basic")
        );
        assert_eq!(find("Stadiums", "Pitch length"), Some("105.0 m"));
        assert_eq!(find("Stadiums", "Pitch width"), Some("68.0 m"));
        assert_eq!(find("Stadiums", "Total Capacity"), Some("65,000"));
        assert_eq!(find("Stadiums", "Built Date"), Some("25/10/2003"));
        assert_eq!(find("Sponsorships", "Kind"), Some("Other"));
        assert_eq!(find("Sponsorships", "Annual Value"), Some("€10,000,000"));
        assert_eq!(find("Sponsorships", "Start"), Some("01/07/2025"));
        assert_eq!(
            find("Affiliates", "Club Names"),
            Some("SL Benfica, Estoril")
        );
        assert_eq!(find("Finances", "1 · Net"), Some("-€250,000"));

        // Re-formatting updates summary and staff roster.
        let usd = Preferences {
            currency_code: String::from("$"),
            wage_period: WagePeriod::Monthly,
            date_style: DateStyle::Iso,
            ..Preferences::default()
        };
        profile.format_with(&usd);
        assert_eq!(
            profile.summary.as_ref().unwrap().latest_balance.as_deref(),
            Some("$15,250,000")
        );
        assert_eq!(
            profile.staff_roster[0].contract_end.as_deref(),
            Some("2027-06-30")
        );
    }
}
