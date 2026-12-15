//! Read-only staff profile drawer state and field grouping from an archived snapshot row.

use crate::i18n;
use crate::preferences::Preferences;
use serde_json::{Map, Value};

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StaffProfile {
    pub save_id: i64,
    pub uid: i64,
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
    pub detail: Detail,
    raw_json: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Detail {
    #[default]
    Loading,
    Ready(Vec<Group>),
    Failed(String),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub fields: Vec<Field>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub label: String,
    pub value: String,
    pub note: Option<&'static str>,
}
fn has_key(keys: &str, key: &str) -> bool {
    keys.split(' ').any(|k| k == key)
}
#[allow(dead_code)]
pub fn groups(json: &str) -> Vec<Group> {
    groups_with(json, &Preferences::default())
}
pub(super) fn should_skip_key(key: &str, parent: &Map<String, Value>) -> bool {
    has_key(
        "unknown team_id team_slot listed_club_uid in_club_lists list_indexes potential_range_code",
        key,
    ) || key.strip_suffix("_code").is_some_and(|b| {
        has_key("gender corporate_facilities kind job", b) && parent.contains_key(b)
    })
}
pub(super) fn resolve_nation(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => n.as_i64().map(|id| crate::nations::label(Some(id)).text),
        _ => None,
    }
}

impl StaffProfile {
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
                        "This staff member is no longer in the imported snapshot.",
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
        if let Ok(v) = serde_json::from_str::<Value>(json)
            && v.is_object()
        {
            let s = |k| v[k].as_str().filter(|s| !s.is_empty());
            if self.name.is_empty()
                && let Some(n) = s("name")
            {
                self.name = n.into();
            }
            self.unique_id = v["unique_id"].as_i64();
            self.job = v["job"].as_str().map(|r| format_coded("job", r));
            self.club_name = s("club_name").map(str::to_owned);
            self.club_uid = v["club_uid"].as_i64();
            self.nation = resolve_nation(v.get("nation_id"));
            self.wage = v["wage"].as_i64().map(|a| prefs.wage(a));
            self.contract_end = s("contract_end").map(|d| prefs.game_date_text(d));
            (self.ca, self.pa, self.age) = (
                v["ability"]["current"].as_i64(),
                v["ability"]["potential"].as_i64(),
                v["age"].as_i64(),
            );
        }
        self.detail = Detail::Ready(groups_with(json, prefs));
    }
}

pub fn groups_with(json: &str, prefs: &Preferences) -> Vec<Group> {
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(json) else {
        let lang = prefs.language;
        return vec![Group {
            title: i18n::tr(lang, "Unreadable row").into(),
            fields: vec![Field {
                label: i18n::tr(lang, "Archived row").into(),
                value: i18n::tr(lang, "The archived row is not a JSON object.").into(),
                note: None,
            }],
        }];
    };
    const ID: &str = "uid unique_id is_human_manager name first_name last_name common_name full_name legal_name birth_date age nation_id";
    let (mut id, mut work, mut contract, mut nested) = (vec![], vec![], vec![], vec![]);
    for (k, v) in &obj {
        if should_skip_key(k, &obj) {
            continue;
        }
        match v {
            Value::Object(inner) => nested.push(Group {
                title: crate::labels::label(k),
                fields: flatten(inner, "", prefs),
            }),
            _ if has_key(ID, k) => id.push(field_with(k, "", v, prefs)),
            _ if has_key("has_contract wage contract_start contract_end", k) => {
                contract.push(field_with(k, "", v, prefs))
            }
            _ => work.push(field_with(k, "", v, prefs)),
        }
    }
    [
        ("Person", id),
        ("Club and job", work),
        ("Contract", contract),
    ]
    .into_iter()
    .map(|(t, fields)| Group {
        title: t.into(),
        fields,
    })
    .chain(nested)
    .filter(|g| !g.fields.is_empty())
    .collect()
}

fn flatten(obj: &Map<String, Value>, prefix: &str, prefs: &Preferences) -> Vec<Field> {
    let mut fields = Vec::new();
    for (k, v) in obj {
        if should_skip_key(k, obj) {
            continue;
        }
        match v {
            Value::Object(inner) => fields.extend(flatten(
                inner,
                &format!("{prefix}{} · ", crate::labels::label(k)),
                prefs,
            )),
            _ => fields.push(field_with(k, prefix, v, prefs)),
        }
    }
    fields
}

pub(super) fn field_with(key: &str, prefix: &str, value: &Value, prefs: &Preferences) -> Field {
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
        k => crate::labels::label(
            k.strip_suffix("_dm")
                .filter(|_| value.is_number())
                .unwrap_or(k),
        ),
    };
    let label = format!("{prefix}{base}");
    if matches!(key, "nation_id" | "fa_nation_id") && !value.is_string() {
        let n = crate::nations::label(value.as_i64());
        return Field {
            label,
            value: n.text,
            note: (!n.note.is_empty()).then_some(n.note),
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
            crate::preferences::group_thousands(n)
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
    Field {
        label,
        value: val,
        note: None,
    }
}

pub(super) fn format_coded(key: &str, raw: &str) -> String {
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
        "gender" | "corporate_facilities" => crate::labels::label(t),
        "job" | "kind" if t.eq_ignore_ascii_case("unknown") => "Other".into(),
        "job" | "kind" => crate::labels::value(key, t),
        _ => crate::labels::value(key, raw),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{DateStyle, WagePeriod};

    const ROW: &str = r#"{"uid":11,"name":"Ana Silva","age":44,"nation_id":7,"club_uid":3,"club_name":"Zeta FC","job":"manager","has_contract":true,"wage":null,"ability":{"current":120,"potential":140},"personality":{"loyalty":12},"unknown":{}}"#;

    #[test]
    fn a_staff_row_reads_as_person_club_contract_then_its_objects() {
        let groups = groups(ROW);
        let titles: Vec<&str> = groups.iter().map(|group| group.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Person",
                "Club and job",
                "Contract",
                "Ability",
                "Personality"
            ]
        );
        let person = &groups[0].fields;
        assert_eq!(person[1].label, "Name");
        assert_eq!(person[1].value, "Ana Silva");
        // The nation stays an id and says why.
        assert_eq!(person[3].value, "7");
        assert_eq!(person[3].note, Some(crate::nations::UNNAMED));
        let contract = &groups[2].fields;
        assert_eq!(contract[0].value, "Yes");
        assert_eq!(contract[1].value, "—", "a missing wage is not a zero");
        assert_eq!(groups[3].fields[1].value, "140");
    }

    #[test]
    fn a_row_that_does_not_parse_says_so() {
        let groups = groups("{oops");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title, "Unreadable row");
    }

    #[test]
    fn only_the_read_the_drawer_asked_for_is_taken() {
        let mut profile = StaffProfile::opening(5, 11, String::from("Ana Silva"));
        // Another staff member, another snapshot: both late answers to an earlier click.
        assert!(!profile.finish(5, 12, Ok(Some(String::from(ROW)))));
        assert!(!profile.finish(4, 11, Ok(Some(String::from(ROW)))));
        assert_eq!(profile.detail, Detail::Loading);
        assert!(profile.finish(5, 11, Ok(Some(String::from(ROW)))));
        assert!(matches!(profile.detail, Detail::Ready(_)));
        // A second answer for the same row does not replace the first.
        assert!(!profile.finish(5, 11, Err(String::from("late"))));
        assert!(matches!(profile.detail, Detail::Ready(_)));
        let mut gone = StaffProfile::opening(5, 99, String::new());
        assert!(gone.finish(5, 99, Ok(None)));
        assert!(matches!(gone.detail, Detail::Failed(_)));
    }

    #[test]
    fn strips_unknown_dumps_redundant_codes_and_formats_summary_with_preferences() {
        let row = r#"{
            "uid": 11,
            "unique_id": 20001234,
            "name": "Ana Silva",
            "birth_date": "1982-05-14",
            "age": 44,
            "nation_id": "Portugal",
            "club_uid": 3,
            "club_name": "SL Benfica",
            "team_id": 99,
            "team_slot": 0,
            "job": "unknown",
            "job_code": 99,
            "listed_club_uid": 3,
            "in_club_lists": true,
            "list_indexes": [0, 1],
            "has_contract": true,
            "wage": 5000,
            "contract_start": "2024-07-01",
            "contract_end": "2028-06-30",
            "ability": {"current": 155, "potential": 170, "potential_range_code": -8},
            "unknown": {"u1": 123, "b2": 45}
        }"#;
        let prefs = Preferences {
            currency_code: String::from("€"),
            wage_period: WagePeriod::Weekly,
            date_style: DateStyle::European,
            ..Preferences::default()
        };
        let mut profile = StaffProfile::opening(5, 11, String::from("Ana Silva"));
        assert!(profile.finish_formatted(5, 11, Ok(Some(String::from(row))), &prefs));

        assert_eq!(profile.unique_id, Some(20001234));
        assert_eq!(profile.job.as_deref(), Some("Other"));
        assert_eq!(profile.club_name.as_deref(), Some("SL Benfica"));
        assert_eq!(profile.nation.as_deref(), Some("Portugal"));
        assert_eq!(profile.wage.as_deref(), Some("€5,000/wk"));
        assert_eq!(profile.contract_end.as_deref(), Some("30/06/2028"));
        assert_eq!(profile.ca, Some(155));
        assert_eq!(profile.pa, Some(170));
        assert_eq!(profile.age, Some(44));

        let Detail::Ready(groups) = &profile.detail else {
            panic!("expected ready detail");
        };
        assert!(
            !groups
                .iter()
                .any(|g| g.title.eq_ignore_ascii_case("unknown")),
            "unknown group must be omitted: {groups:?}"
        );
        let all_labels: Vec<&str> = groups
            .iter()
            .flat_map(|g| g.fields.iter().map(|f| f.label.as_str()))
            .collect();
        for forbidden in [
            "Job Code",
            "Team ID",
            "Team Slot",
            "Listed Club UID",
            "In Club Lists",
            "List Indexes",
            "Potential Range Code",
        ] {
            assert!(
                !all_labels.contains(&forbidden),
                "{forbidden} should be omitted: {all_labels:?}"
            );
        }
        let find_value = |label: &str| {
            groups
                .iter()
                .flat_map(|g| g.fields.iter())
                .find(|f| f.label == label)
                .map(|f| f.value.as_str())
        };
        assert_eq!(find_value("Job"), Some("Other"));
        assert_eq!(find_value("Nation"), Some("Portugal"));
        assert_eq!(find_value("Wage"), Some("€5,000/wk"));
        assert_eq!(find_value("Birth Date"), Some("14/05/1982"));
        assert_eq!(find_value("Contract Start"), Some("01/07/2024"));
        assert_eq!(find_value("Contract End"), Some("30/06/2028"));

        // Re-formatting with new preferences updates both summary and groups.
        let yearly_iso = Preferences {
            currency_code: String::from("£"),
            wage_period: WagePeriod::Yearly,
            date_style: DateStyle::Iso,
            ..Preferences::default()
        };
        profile.format_with(&yearly_iso);
        assert_eq!(profile.wage.as_deref(), Some("£260,000/yr"));
        assert_eq!(profile.contract_end.as_deref(), Some("2028-06-30"));
    }
}
