//! The staff profile drawer's state and wording: which staff member is open, whether their row
//! has arrived, and that row's fields grouped the way a reader looks for them.
//!
//! The drawer only reads. Every field comes from the staff member's archived row in the selected
//! snapshot, the same row `fm-store` keeps for the Staff table, so nothing here touches the save.

use serde_json::{Map, Value};

/// The staff member a click opened and how far their row has got.
#[derive(Debug, Clone, PartialEq)]
pub struct StaffProfile {
    pub save_id: i64,
    pub uid: i64,
    /// The name from the table row, shown while the archived row is read.
    pub name: String,
    pub detail: Detail,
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

impl StaffProfile {
    /// A drawer opened on a row, waiting for its archived fields.
    pub fn opening(save_id: i64, uid: i64, name: String) -> Self {
        Self {
            save_id,
            uid,
            name,
            detail: Detail::Loading,
        }
    }

    /// Take a read's outcome if it is the one this drawer asked for; a read for another staff
    /// member or snapshot, or one that arrives after this drawer already has its answer, is
    /// dropped. Returns whether it was taken.
    pub fn finish(
        &mut self,
        save_id: i64,
        uid: i64,
        result: Result<Option<String>, String>,
    ) -> bool {
        if (self.save_id, self.uid) != (save_id, uid) || self.detail != Detail::Loading {
            return false;
        }
        self.detail = match result {
            Ok(Some(json)) => Detail::Ready(groups(&json)),
            Ok(None) => Detail::Failed(String::from(
                "This staff member is no longer in the imported snapshot.",
            )),
            Err(error) => Detail::Failed(error),
        };
        true
    }
}

/// A staff row's fields under headings: who they are, where they work, their contract, then
/// each object the reader wrote (ability, personality, attributes, preferences and any it could
/// not name) as its own group, in the row's order.
pub fn groups(json: &str) -> Vec<Group> {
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
        match value {
            Value::Object(inner) => nested.push(Group {
                title: crate::labels::label(key),
                fields: flatten(inner, ""),
            }),
            _ if IDENTITY.contains(&key.as_str()) => identity.push(field(key, "", value)),
            _ if CONTRACT.contains(&key.as_str()) => contract.push(field(key, "", value)),
            _ => work.push(field(key, "", value)),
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

/// An object's fields as one list, a deeper object's fields named after it.
fn flatten(object: &Map<String, Value>, prefix: &str) -> Vec<Field> {
    let mut fields = Vec::new();
    for (key, value) in object {
        match value {
            Value::Object(inner) => {
                let prefix = format!("{prefix}{} · ", crate::labels::label(key));
                fields.extend(flatten(inner, &prefix));
            }
            _ => fields.push(field(key, prefix, value)),
        }
    }
    fields
}

pub(super) fn field(key: &str, prefix: &str, value: &Value) -> Field {
    let label = format!("{prefix}{}", crate::labels::label(key));
    if matches!(key, "nation_id" | "fa_nation_id") && !value.is_string() {
        let nation = crate::nations::label(value.as_i64());
        return Field {
            label,
            value: nation.text,
            note: (!nation.note.is_empty()).then_some(nation.note),
        };
    }
    let raw = match value {
        Value::Null => return field_text(label, String::from("—")),
        Value::Bool(true) => String::from("Yes"),
        Value::Bool(false) => String::from("No"),
        Value::String(text) => text.clone(),
        Value::Array(items) if items.is_empty() => return field_text(label, String::from("—")),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    };
    field_text(label, crate::labels::value(key, &raw))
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
}
