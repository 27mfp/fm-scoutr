//! Read-only club profile assembled from archived records in one snapshot.
pub use super::staff_profile::{Detail, Field, Group};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct ClubProfile {
    pub save_id: i64,
    pub uid: i64,
    pub name: String,
    pub detail: Detail,
}

impl ClubProfile {
    pub fn opening(save_id: i64, uid: i64, name: String) -> Self {
        Self {
            save_id,
            uid,
            name,
            detail: Detail::Loading,
        }
    }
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
            Ok(Some(json)) => match serde_json::from_str::<Value>(&json) {
                Ok(Value::Object(sections)) => Detail::Ready(
                    sections
                        .iter()
                        .map(|(key, value)| {
                            let mut fields = Vec::new();
                            flatten(value, "", &mut fields);
                            Group {
                                title: crate::labels::label(key),
                                fields,
                            }
                        })
                        .collect(),
                ),
                _ => Detail::Failed(String::from("The archived club profile is unreadable.")),
            },
            Ok(None) => Detail::Failed(String::from(
                "This club is no longer in the imported snapshot.",
            )),
            Err(error) => Detail::Failed(error),
        };
        true
    }
}

fn flatten(value: &Value, prefix: &str, fields: &mut Vec<Field>) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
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
                    );
                } else {
                    fields.push(super::staff_profile::field(key, prefix, value));
                }
            }
        }
        Value::Array(rows) if !rows.is_empty() => {
            for (i, row) in rows.iter().enumerate() {
                flatten(row, &format!("{prefix}{} · ", i + 1), fields);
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
}
