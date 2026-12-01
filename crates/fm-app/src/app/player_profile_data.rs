//! The Football Manager player-profile taxonomy. Keep these names explicit: attributes that
//! happen to be adjacent in the save's byte layout do not belong to the same UI category.
//! The five hidden ratings are intentionally not counted as visible Mental/Physical ratings.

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

fn push_fields(
    object: &serde_json::Map<String, serde_json::Value>,
    depth: usize,
    out: &mut Vec<ProfileField>,
) {
    use serde_json::Value;
    for (key, value) in object {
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
}

fn field_text(key: &str, value: &serde_json::Value) -> FieldValue {
    use serde_json::Value;
    let text = match value {
        Value::Null => return FieldValue::Missing,
        Value::Bool(true) => String::from("Yes"),
        Value::Bool(false) => String::from("No"),
        Value::String(text) if text.trim().is_empty() => return FieldValue::Missing,
        Value::String(text) => crate::labels::value(key, text),
        Value::Number(number) => number.to_string(),
        Value::Array(items) if items.is_empty() => return FieldValue::Missing,
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => crate::labels::value(key, text),
                Value::Null => String::from("—"),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(_) => return FieldValue::Missing,
    };
    FieldValue::Text(text)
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
    use std::collections::HashSet;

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
}
