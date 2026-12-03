//! Labels in any client language (ADR 0013). A flow names a label the way it reads in Portuguese
//! or English; [`localized`] adds what that label reads in the language the game runs now, from
//! the game's own string table, so the same match finds the same element in any language.
//!
//! The ids behind each label are generated into [`label_ids`] by `tools/lang/label_ids.py` from
//! captures taken with the game's ShowIDs switch on. A label the table does not know, or a bridge
//! without the `translations` op, falls back to the label's own text.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::game::bridge;
use crate::game::label_ids::LABEL_IDS;

/// How long one read of the string table is trusted. The client's language changes only through
/// its preferences, so a stale read costs at most this long after a change.
#[cfg_attr(test, allow(dead_code))]
const FRESH: Duration = Duration::from_secs(60);

/// The current language's text for every id in [`LABEL_IDS`], and when it was read. An empty map
/// means the read failed (no game, or a plugin without the op): labels match by their own text.
#[cfg_attr(test, allow(dead_code))]
struct Table {
    read: Instant,
    strings: HashMap<u32, String>,
}

#[cfg_attr(test, allow(dead_code))]
static TABLE: Mutex<Option<Table>> = Mutex::new(None);

/// A label as every comparison here sees it: no surrounding or repeated space, lowercase.
pub(crate) fn norm(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The translation ids generated for `label`, if any.
pub(crate) fn ids(label: &str) -> &'static [u32] {
    let key = norm(label);
    LABEL_IDS
        .binary_search_by(|(known, _)| (*known).cmp(key.as_str()))
        .map(|at| LABEL_IDS[at].1)
        .unwrap_or(&[])
}

/// `labels` normalised, followed by what each reads in the client's current language, without
/// repeats. The first entries are always the labels themselves, so a caller that reports what it
/// looked for can keep quoting them.
pub(crate) fn localized(labels: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for label in labels {
        let key = norm(label);
        if !out.contains(&key) {
            out.push(key);
        }
    }
    let wanted: Vec<u32> = labels
        .iter()
        .flat_map(|label| ids(label))
        .copied()
        .collect();
    if wanted.is_empty() {
        return out;
    }
    with_table(|strings| {
        for id in &wanted {
            if let Some(text) = strings.get(id) {
                let text = norm(text);
                if !text.is_empty() && !out.contains(&text) {
                    out.push(text);
                }
            }
        }
    });
    out
}

/// Whether `text` reads as one of `labels` in any language [`localized`] knows.
pub(crate) fn is_label(text: &str, labels: &[&str]) -> bool {
    let text = norm(text);
    localized(labels).iter().any(|want| *want == text)
}

/// Whether `text` reads as, or contains, one of `labels` in any language [`localized`] knows. For
/// the few labels the game draws inside a longer text ("Tarefas activas (3)").
pub(crate) fn contains_label(text: &str, labels: &[&str]) -> bool {
    let text = norm(text);
    localized(labels)
        .iter()
        .any(|want| text.contains(want.as_str()))
}

#[cfg(not(test))]
fn with_table(use_strings: impl FnOnce(&HashMap<u32, String>)) {
    let mut table = TABLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if table.as_ref().is_none_or(|t| t.read.elapsed() > FRESH) {
        *table = Some(Table {
            read: Instant::now(),
            strings: read_table().unwrap_or_default(),
        });
    }
    if let Some(table) = table.as_ref() {
        use_strings(&table.strings);
    }
}

/// In tests the table is whatever [`testing::set`] put there, so a scripted bridge sees no
/// `translations` request it did not script.
#[cfg(test)]
fn with_table(use_strings: impl FnOnce(&HashMap<u32, String>)) {
    testing::TABLE.with(|table| use_strings(&table.borrow()));
}

/// Every id in [`LABEL_IDS`] in the client's language, through the bridge's `translations` op.
#[cfg_attr(test, allow(dead_code))]
fn read_table() -> Option<HashMap<u32, String>> {
    let mut all: Vec<u32> = LABEL_IDS
        .iter()
        .flat_map(|(_, ids)| *ids)
        .copied()
        .collect();
    all.sort_unstable();
    all.dedup();
    let mut fields = Map::new();
    fields.insert("ids".into(), json!(all));
    let reply = bridge::request("translations", fields).ok()?;
    Some(parse_strings(&reply))
}

/// The `strings` of a `translations` reply. While the game's ShowIDs switch is on (a capture aid)
/// every text carries its id as a prefix (`35664:Overview`); that prefix is not the label.
fn parse_strings(reply: &Value) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    if let Some(strings) = reply["strings"].as_object() {
        for (id, text) in strings {
            let (Ok(id), Some(text)) = (id.parse::<u32>(), text.as_str()) else {
                continue;
            };
            let text = match text.split_once(':') {
                Some((prefix, rest)) if prefix.parse::<u32>() == Ok(id) => rest,
                _ => text,
            };
            let text = without_agreement(text);
            if !text.trim().is_empty() {
                out.insert(id, text);
            }
        }
    }
    out
}

/// `text` without the agreement markers the string table glues to an inflected word, which the
/// game drops when it draws the label: a gender in Portuguese (`Camadas Jovensmale_club#1`,
/// `…female_team#2`, `Pendentes.male#1`), the noun agreed with in English
/// (`Youth Setupclub#1`, `Player Databaseteam#1`). A variable stands on its own (`team#1`,
/// `number#1 days`) and is kept.
fn without_agreement(text: &str) -> String {
    const NOUNS: [&str; 3] = ["team", "person", "club"];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(hash) = rest.find('#') {
        let digits = rest[hash + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        let before = &rest[..hash];
        let run = before.len()
            - before
                .trim_end_matches(|c: char| c.is_ascii_lowercase() || c == '_')
                .len();
        let word = &before[before.len() - run..];
        let gender = word.rfind("male").filter(|&at| {
            let tail = &word[at + "male".len()..];
            tail.is_empty()
                || tail
                    .strip_prefix('_')
                    .is_some_and(|t| !t.is_empty() && !t.contains('_'))
        });
        let glued = |noun: &str| {
            word.ends_with(noun)
                && before[..before.len() - noun.len()]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphabetic)
        };
        let marker = match gender {
            _ if digits == 0 => None,
            Some(at) => {
                let at = before.len() - run + at;
                Some(if before[..at].ends_with("fe") {
                    at - 2
                } else {
                    at
                })
            }
            None => NOUNS
                .iter()
                .find(|noun| glued(noun))
                .map(|noun| before.len() - noun.len()),
        };
        match marker {
            Some(start) => out.push_str(&rest[..start]),
            None => out.push_str(&rest[..hash + 1 + digits]),
        }
        rest = &rest[hash + 1 + digits..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
pub(crate) mod testing {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        pub(super) static TABLE: RefCell<HashMap<u32, String>> = RefCell::new(HashMap::new());
    }

    /// Make the client read `strings` (id, text) for the rest of this test's thread.
    pub(crate) fn set(strings: &[(u32, &str)]) {
        TABLE.with(|table| {
            *table.borrow_mut() = strings
                .iter()
                .map(|(id, text)| (*id, text.to_string()))
                .collect();
        });
    }

    /// Read every label generated for `label` as `text`: the client in a language whose word for
    /// it is `text`.
    pub(crate) fn translate(label: &str, text: &str) {
        let ids = super::ids(label);
        assert!(!ids.is_empty(), "no ids are generated for {label:?}");
        TABLE.with(|table| {
            let mut table = table.borrow_mut();
            for id in ids {
                table.insert(*id, text.to_string());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generated_table_is_sorted_and_normalised() {
        for pair in LABEL_IDS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "{:?} before {:?}",
                pair[0].0,
                pair[1].0
            );
        }
        for (label, ids) in LABEL_IDS {
            assert_eq!(norm(label), *label);
            assert!(!ids.is_empty(), "{label} has no ids");
        }
    }

    #[test]
    fn a_label_reads_as_itself_without_the_table() {
        testing::set(&[]);
        assert_eq!(
            localized(&["Visão Geral", "Overview"]),
            ["visão geral", "overview"]
        );
        assert!(is_label("  Visão  geral ", &["visão geral"]));
    }

    #[test]
    fn a_label_reads_in_the_clients_language() {
        testing::translate("visão geral", "Übersicht");
        assert!(is_label("Übersicht", &["visão geral"]));
        assert!(!is_label("Übersicht", &["mensagens"]));
    }

    #[test]
    fn a_show_ids_prefix_is_not_part_of_the_text() {
        let strings =
            parse_strings(&json!({"strings": {"35664": "35664:Overview", "7": "12:00", "8": ""}}));
        assert_eq!(strings[&35664], "Overview");
        assert_eq!(strings[&7], "12:00");
        assert!(!strings.contains_key(&8));
    }

    #[test]
    fn an_agreement_marker_is_not_part_of_the_text() {
        assert_eq!(
            without_agreement("Camadas Jovensmale_club#1"),
            "Camadas Jovens"
        );
        assert_eq!(
            without_agreement("Sem jogadoresfemale_team#12 aqui"),
            "Sem jogadores aqui"
        );
        assert_eq!(without_agreement("Pendentes.male#1"), "Pendentes.");
        assert_eq!(without_agreement("Female players"), "Female players");
        assert_eq!(without_agreement("male_x"), "male_x");
        assert_eq!(without_agreement("Youth Setupclub#1"), "Youth Setup");
        assert_eq!(
            without_agreement("Player Databaseteam#1"),
            "Player Database"
        );
        assert_eq!(
            without_agreement("Unhappyperson#2 players"),
            "Unhappy players"
        );
        assert_eq!(without_agreement("team#1"), "team#1");
        assert_eq!(without_agreement("number#1 days"), "number#1 days");
        assert_eq!(without_agreement("(team#1)"), "(team#1)");
    }
}
