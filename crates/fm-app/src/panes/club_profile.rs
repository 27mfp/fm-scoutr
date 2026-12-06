//! Read-only club profile assembled from archived records in one snapshot.
pub use super::staff_profile::{Detail, Field, Group};
use serde_json::{Map, Value};

use crate::preferences::Preferences;

/// Headline facts extracted from a club's archived profile sections for the drawer overview card.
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

/// One row of a club's staff roster table.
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
#[derive(Debug, Clone, PartialEq)]
pub struct ClubProfile {
    pub save_id: i64,
    pub uid: i64,
    pub name: String,
    pub summary: Option<ClubSummary>,
    pub staff_roster: Vec<ClubStaffItem>,
    pub detail: Detail,
    raw_json: Option<String>,
}

impl ClubProfile {
    pub fn opening(save_id: i64, uid: i64, name: String) -> Self {
        Self {
            save_id,
            uid,
            name,
            summary: None,
            staff_roster: Vec::new(),
            detail: Detail::Loading,
            raw_json: None,
        }
    }

    /// Take a read's outcome formatted with default preferences.
    #[cfg(test)]
    pub fn finish(
        &mut self,
        save_id: i64,
        uid: i64,
        result: Result<Option<String>, String>,
    ) -> bool {
        self.finish_formatted(save_id, uid, result, &Preferences::default())
    }

    /// Take a read's outcome formatted with the reader's display preferences.
    pub fn finish_formatted(
        &mut self,
        save_id: i64,
        uid: i64,
        result: Result<Option<String>, String>,
        prefs: &Preferences,
    ) -> bool {
        if (self.save_id, self.uid) != (save_id, uid) || self.detail != Detail::Loading {
            return false;
        }
        match result {
            Ok(Some(json)) => {
                self.raw_json = Some(json);
                self.apply_preferences(prefs);
            }
            Ok(None) => {
                self.detail = Detail::Failed(String::from(
                    "This club is no longer in the imported snapshot.",
                ));
            }
            Err(error) => {
                self.detail = Detail::Failed(error);
            }
        }
        true
    }

    /// Re-format all sections, summary metrics, and staff roster with updated display preferences.
    #[allow(dead_code)]
    pub fn format_with(&mut self, prefs: &Preferences) {
        if self.raw_json.is_some() {
            self.apply_preferences(prefs);
        }
    }

    fn apply_preferences(&mut self, prefs: &Preferences) {
        let Some(json) = self.raw_json.as_deref() else {
            return;
        };
        match serde_json::from_str::<Value>(json) {
            Ok(Value::Object(sections)) => {
                let staff_roster = extract_staff_roster(&sections, prefs);
                let summary = extract_summary(&sections, &self.name, staff_roster.len(), prefs);
                let groups = sections
                    .iter()
                    .filter(|(key, _)| !super::staff_profile::should_skip_key(key, &sections))
                    .map(|(key, value)| {
                        let mut fields = Vec::new();
                        flatten(value, "", &mut fields, prefs);
                        Group {
                            title: crate::labels::label(key),
                            fields,
                        }
                    })
                    .collect();
                self.summary = Some(summary);
                self.staff_roster = staff_roster;
                self.detail = Detail::Ready(groups);
            }
            _ => {
                self.summary = None;
                self.staff_roster.clear();
                self.detail =
                    Detail::Failed(String::from("The archived club profile is unreadable."));
            }
        }
    }
}

fn extract_summary(
    sections: &Map<String, Value>,
    fallback_name: &str,
    staff_count: usize,
    prefs: &Preferences,
) -> ClubSummary {
    let club = sections.get("club").and_then(Value::as_object);
    let name = club
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name)
        .to_owned();
    let short_name = club
        .and_then(|c| c.get("short_name"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let nation = club.and_then(|c| super::staff_profile::resolve_nation(c.get("nation_id")));
    let reputation = club
        .and_then(|c| c.get("reputation"))
        .and_then(Value::as_i64);
    let gender = club
        .and_then(|c| c.get("gender"))
        .and_then(Value::as_str)
        .map(|g| super::staff_profile::format_coded("gender", g));

    let latest_finance = sections
        .get("finances")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter().filter_map(Value::as_object).max_by(|a, b| {
                let a_month = a.get("month").and_then(Value::as_str).unwrap_or("");
                let b_month = b.get("month").and_then(Value::as_str).unwrap_or("");
                a_month.cmp(b_month)
            })
        });
    let latest_balance = latest_finance
        .and_then(|f| f.get("balance"))
        .and_then(Value::as_i64)
        .map(|amount| prefs.signed_money(amount));
    let transfer_budget = latest_finance
        .and_then(|f| {
            f.get("transfer_budget_remaining")
                .or_else(|| f.get("transfer_budget_allocated"))
        })
        .and_then(Value::as_i64)
        .map(|amount| prefs.signed_money(amount));
    let wage_budget = latest_finance
        .and_then(|f| f.get("wage_budget_weekly"))
        .and_then(Value::as_i64)
        .map(|amount| prefs.wage(amount));

    let primary_stadium = sections
        .get("stadiums")
        .and_then(Value::as_array)
        .and_then(|rows| rows.iter().find_map(Value::as_object));
    let stadium_name = primary_stadium
        .and_then(|s| s.get("name"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let stadium_capacity = primary_stadium
        .and_then(|s| {
            s.get("total_capacity")
                .or_else(|| s.get("capacity"))
                .or_else(|| s.get("seated_capacity"))
                .or_else(|| s.get("seating_capacity"))
        })
        .and_then(Value::as_i64)
        .map(crate::preferences::group_thousands);

    ClubSummary {
        name,
        short_name,
        nation,
        reputation,
        gender,
        latest_balance,
        transfer_budget,
        wage_budget,
        stadium_name,
        stadium_capacity,
        staff_count,
    }
}

fn extract_staff_roster(sections: &Map<String, Value>, prefs: &Preferences) -> Vec<ClubStaffItem> {
    let Some(rows) = sections.get("staff").and_then(Value::as_array) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(Value::as_object)
        .map(|row| {
            let name = row
                .get("name")
                .or_else(|| row.get("full_name"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("Unnamed")
                .to_owned();
            let job = row
                .get("job")
                .and_then(Value::as_str)
                .map(|raw| super::staff_profile::format_coded("job", raw))
                .unwrap_or_else(|| String::from("Other"));
            ClubStaffItem {
                uid: row.get("uid").and_then(Value::as_i64),
                unique_id: row.get("unique_id").and_then(Value::as_i64),
                name,
                job,
                age: row.get("age").and_then(Value::as_i64),
                ca: row
                    .get("ability")
                    .and_then(|a| a.get("current"))
                    .and_then(Value::as_i64),
                pa: row
                    .get("ability")
                    .and_then(|a| a.get("potential"))
                    .and_then(Value::as_i64),
                wage: row
                    .get("wage")
                    .and_then(Value::as_i64)
                    .map(|amount| prefs.wage(amount)),
                contract_end: row
                    .get("contract_end")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|date| prefs.game_date_text(date)),
            }
        })
        .collect()
}

fn flatten(value: &Value, prefix: &str, fields: &mut Vec<Field>, prefs: &Preferences) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                if super::staff_profile::should_skip_key(key, object) {
                    continue;
                }
                if value.is_object()
                    || value.is_array()
                        && value
                            .as_array()
                            .is_some_and(|a| a.iter().any(Value::is_object))
                {
                    flatten(
                        value,
                        &format!("{prefix}{} · ", crate::labels::label(key)),
                        fields,
                        prefs,
                    );
                } else {
                    fields.push(super::staff_profile::field_with(key, prefix, value, prefs));
                }
            }
        }
        Value::Array(rows) if !rows.is_empty() => {
            for (i, row) in rows.iter().enumerate() {
                flatten(row, &format!("{prefix}{} · ", i + 1), fields, prefs);
            }
        }
        Value::Null | Value::Array(_) => fields.push(Field {
            label: String::from("Records"),
            value: String::from(if value.is_null() {
                "Not imported in this snapshot"
            } else {
                "None recorded"
            }),
            note: None,
        }),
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
