//! The staff profile drawer's state and wording: which staff member is open, whether their row
//! has arrived, and that row's fields grouped the way a reader looks for them.
//!
//! The drawer only reads. Every field comes from the staff member's archived row in the selected
//! snapshot, the same row `fm-store` keeps for the Staff table, so nothing here touches the save.

use serde_json::{Map, Value};

use crate::preferences::Preferences;

/// The staff member a click opened and how far their row has got.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct StaffProfile {
    pub save_id: i64,
    pub uid: i64,
    /// The name from the table row, shown while the archived row is read.
    pub name: String,
    pub unique_id: Option<i64>,
    pub job: Option<String>,
    pub club_name: Option<String>,
    pub nation: Option<String>,
    pub wage: Option<String>,
    pub contract_end: Option<String>,
    pub ca: Option<i64>,
    pub pa: Option<i64>,
    pub age: Option<i64>,
    pub detail: Detail,
    raw_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Detail {
    Loading,
    Ready(Vec<Group>),
    Failed(String),
}

/// One heading of the drawer and the fields under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub label: String,
    pub value: String,
    /// A note for a value that needs one, such as a nation shown as its id.
    pub note: Option<&'static str>,
}

const IDENTITY: &[&str] = &[
    "uid",
    "unique_id",
    "is_human_manager",
    "name",
    "first_name",
    "last_name",
    "common_name",
    "full_name",
    "legal_name",
    "birth_date",
    "age",
    "nation_id",
];
const CONTRACT: &[&str] = &["has_contract", "wage", "contract_start", "contract_end"];

const SIGNED_MONEY_FIELDS: &[&str] = &[
    "balance",
    "transfer_budget_allocated",
    "transfer_budget_remaining",
    "income_excluding_transfers",
    "net_transfers",
    "wage_bill",
    "net",
    "expenditure_excluding_transfers",
    "total_income",
    "total_expenditure",
];
const UNSIGNED_MONEY_FIELDS: &[&str] = &["total_value", "annual_value"];
const WAGE_FIELDS: &[&str] = &["wage", "wage_budget_weekly", "wage_payroll_weekly"];
const DATE_FIELDS: &[&str] = &[
    "start",
    "end",
    "month",
    "built_date",
    "rebuilt_date",
    "birth_date",
    "contract_start",
    "contract_end",
];
const CAPACITY_FIELDS: &[&str] = &[
    "capacity",
    "total_capacity",
    "seated_capacity",
    "seating_capacity",
    "expansion_capacity",
];

impl StaffProfile {
    /// A drawer opened on a row, waiting for its archived fields.
    pub fn opening(save_id: i64, uid: i64, name: String) -> Self {
        Self {
            save_id,
            uid,
            name,
            unique_id: None,
            job: None,
            club_name: None,
            nation: None,
            wage: None,
            contract_end: None,
            ca: None,
            pa: None,
            age: None,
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

    /// Take a read's outcome if it is the one this drawer asked for; a read for another staff
    /// member or snapshot, or one that arrives after this drawer already has its answer, is
    /// dropped. Returns whether it was taken.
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
                    "This staff member is no longer in the imported snapshot.",
                ));
            }
            Err(error) => {
                self.detail = Detail::Failed(error);
            }
        }
        true
    }

    /// Re-format this profile's money, wages, dates, and summary fields with updated preferences.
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
        if let Ok(Value::Object(object)) = serde_json::from_str::<Value>(json) {
            if self.name.is_empty()
                && let Some(name) = object.get("name").and_then(Value::as_str)
                && !name.is_empty()
            {
                self.name = name.to_owned();
            }
            self.unique_id = object.get("unique_id").and_then(Value::as_i64);
            self.job = object
                .get("job")
                .and_then(Value::as_str)
                .map(|raw| format_coded("job", raw));
            self.club_name = object
                .get("club_name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            self.nation = resolve_nation(object.get("nation_id"));
            self.wage = object
                .get("wage")
                .and_then(Value::as_i64)
                .map(|amount| prefs.wage(amount));
            self.contract_end = object
                .get("contract_end")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|date| prefs.game_date_text(date));
            self.ca = object
                .get("ability")
                .and_then(|ability| ability.get("current"))
                .and_then(Value::as_i64);
            self.pa = object
                .get("ability")
                .and_then(|ability| ability.get("potential"))
                .and_then(Value::as_i64);
            self.age = object.get("age").and_then(Value::as_i64);
        }
        self.detail = Detail::Ready(groups_with(json, prefs));
    }
}

/// A staff row's fields under headings formatted with default preferences.
#[allow(dead_code)]
pub fn groups(json: &str) -> Vec<Group> {
    groups_with(json, &Preferences::default())
}

/// A staff row's fields under headings: who they are, where they work, their contract, then
/// each object the reader wrote (ability, personality, attributes, preferences) as its own
/// group, in the row's order, with internal decoder dumps omitted and values formatted via `prefs`.
pub fn groups_with(json: &str, prefs: &Preferences) -> Vec<Group> {
    let object = match serde_json::from_str::<Value>(json) {
        Ok(Value::Object(object)) => object,
        Ok(_) | Err(_) => {
            return vec![Group {
                title: String::from("Unreadable row"),
                fields: vec![Field {
                    label: String::from("Archived row"),
                    value: String::from("The archived row is not a JSON object."),
                    note: None,
                }],
            }];
        }
    };
    let mut identity = Vec::new();
    let mut work = Vec::new();
    let mut contract = Vec::new();
    let mut nested = Vec::new();
    for (key, value) in &object {
        if should_skip_key(key, &object) {
            continue;
        }
        match value {
            Value::Object(inner) => nested.push(Group {
                title: crate::labels::label(key),
                fields: flatten(inner, "", prefs),
            }),
            _ if IDENTITY.contains(&key.as_str()) => {
                identity.push(field_with(key, "", value, prefs))
            }
            _ if CONTRACT.contains(&key.as_str()) => {
                contract.push(field_with(key, "", value, prefs))
            }
            _ => work.push(field_with(key, "", value, prefs)),
        }
    }
    [
        ("Person", identity),
        ("Club and job", work),
        ("Contract", contract),
    ]
    .into_iter()
    .map(|(title, fields)| Group {
        title: String::from(title),
        fields,
    })
    .chain(nested)
    .filter(|group| !group.fields.is_empty())
    .collect()
}

/// Internal decoder keys and redundant numeric codes that should never clutter a profile drawer.
pub(super) fn should_skip_key(key: &str, parent: &Map<String, Value>) -> bool {
    match key {
        "unknown"
        | "team_id"
        | "team_slot"
        | "listed_club_uid"
        | "in_club_lists"
        | "list_indexes"
        | "potential_range_code" => true,
        "gender_code" => parent.contains_key("gender"),
        "corporate_facilities_code" => parent.contains_key("corporate_facilities"),
        "kind_code" => parent.contains_key("kind"),
        "job_code" => parent.contains_key("job"),
        _ => false,
    }
}

/// An object's fields as one list, a deeper object's fields named after it.
fn flatten(object: &Map<String, Value>, prefix: &str, prefs: &Preferences) -> Vec<Field> {
    let mut fields = Vec::new();
    for (key, value) in object {
        if should_skip_key(key, object) {
            continue;
        }
        match value {
            Value::Object(inner) => {
                let prefix = format!("{prefix}{} · ", crate::labels::label(key));
                fields.extend(flatten(inner, &prefix, prefs));
            }
            _ => fields.push(field_with(key, prefix, value, prefs)),
        }
    }
    fields
}

pub(super) fn field_with(key: &str, prefix: &str, value: &Value, prefs: &Preferences) -> Field {
    let label = field_label(key, prefix, value);
    if matches!(key, "nation_id" | "fa_nation_id") && !value.is_string() {
        let nation = crate::nations::label(value.as_i64());
        return Field {
            label,
            value: nation.text,
            note: (!nation.note.is_empty()).then_some(nation.note),
        };
    }
    if value.is_null() {
        return field_text(label, String::from("—"));
    }
    if SIGNED_MONEY_FIELDS.contains(&key)
        && let Some(amount) = value.as_i64()
    {
        return field_text(label, prefs.signed_money(amount));
    }
    if UNSIGNED_MONEY_FIELDS.contains(&key)
        && let Some(amount) = value.as_i64()
    {
        return field_text(label, prefs.money(amount));
    }
    if WAGE_FIELDS.contains(&key)
        && let Some(amount) = value.as_i64()
    {
        return field_text(label, prefs.wage(amount));
    }
    if DATE_FIELDS.contains(&key)
        && let Some(date) = value.as_str()
    {
        let trimmed = date.trim();
        return field_text(
            label,
            if trimmed.is_empty() {
                String::from("—")
            } else {
                prefs.game_date_text(trimmed)
            },
        );
    }
    if key.ends_with("_dm")
        && let Some(dm) = value.as_f64()
    {
        return field_text(label, format!("{:.1} m", dm / 10.0));
    }
    if CAPACITY_FIELDS.contains(&key)
        && let Some(cap) = value.as_i64()
    {
        return field_text(label, crate::preferences::group_thousands(cap));
    }
    let formatted = match value {
        Value::Bool(true) => String::from("Yes"),
        Value::Bool(false) => String::from("No"),
        Value::String(text) => format_coded(key, text),
        Value::Array(items) => {
            let joined: Vec<String> = items
                .iter()
                .filter(|item| !item.is_null())
                .map(|item| match item {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .filter(|text| !text.trim().is_empty())
                .collect();
            if joined.is_empty() {
                String::from("—")
            } else {
                joined.join(", ")
            }
        }
        other => other.to_string(),
    };
    field_text(label, formatted)
}

fn field_label(key: &str, prefix: &str, value: &Value) -> String {
    let base = match key {
        "pitch_length_dm" => String::from("Pitch length"),
        "pitch_width_dm" => String::from("Pitch width"),
        "pitch_min_length_dm" => String::from("Pitch min length"),
        "pitch_min_width_dm" => String::from("Pitch min width"),
        "pitch_max_length_dm" => String::from("Pitch max length"),
        "pitch_max_width_dm" => String::from("Pitch max width"),
        "nation_id" if value.is_string() => String::from("Nation"),
        "fa_nation_id" if value.is_string() => String::from("FA Nation"),
        other => match other.strip_suffix("_dm") {
            Some(stripped) if value.is_number() => crate::labels::label(stripped),
            _ => crate::labels::label(other),
        },
    };
    format!("{prefix}{base}")
}

pub(super) fn format_coded(key: &str, raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::from("—");
    }
    match key {
        "gender" => {
            if trimmed.eq_ignore_ascii_case("men") {
                String::from("Men's")
            } else if trimmed.eq_ignore_ascii_case("women") {
                String::from("Women's")
            } else if trimmed.eq_ignore_ascii_case("unknown") {
                String::from("Unspecified")
            } else {
                crate::labels::label(trimmed)
            }
        }
        "corporate_facilities" => {
            if trimmed.eq_ignore_ascii_case("unknown") {
                String::from("Unspecified")
            } else {
                crate::labels::label(trimmed)
            }
        }
        "job" | "kind" => {
            if trimmed.eq_ignore_ascii_case("unknown") {
                String::from("Other")
            } else {
                crate::labels::value(key, trimmed)
            }
        }
        _ => crate::labels::value(key, raw),
    }
}

pub(super) fn resolve_nation(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        Value::Number(number) => number
            .as_i64()
            .map(|id| crate::nations::label(Some(id)).text),
        _ => None,
    }
}

fn field_text(label: String, value: String) -> Field {
    Field {
        label,
        value,
        note: None,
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
