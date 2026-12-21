//! The window's words for the machine names a save and its catalog are written in.
//!
//! A save is JSON keys and codes: `head_physio`, `player-season-history`, `ca`, a staff member's
//! `job`, a season line's `kind`. The window would otherwise show them the way the file wrote
//! them, which is right for the reader checking a value against the save and wrong for the
//! reader browsing one. These two functions are the whole translation, so a column header, a
//! picker button and a detail line cannot disagree about what a field is called.
//!
//! Nothing here knows what a field means; it knows how a name is written. A word this module has
//! no reason to know is left exactly as it arrived, because the alternative — capitalising every
//! word it does not recognise — mangles an acronym and re-capitalises a name.

/// The words the repository itself writes as capitals, so a lowercase machine name reads the
/// way the rest of the code writes it: the window's own `ca` and `pa` columns, the `uid` and
/// `nation_id` fields of every exported row.
const ACRONYMS: &[&str] = &["ca", "id", "pa", "uid"];

/// The fields whose values are codes rather than words. A staff member's job is exported as a
/// label from `fm_core::staff`'s job table, and a season line's `kind` comes from the season
/// layouts' `kind_names`; both are `assistant_manager`-shaped words, not prose.
const CODED_FIELDS: &[&str] = &["job", "kind"];

/// How a machine name is written: `head_physio` reads as `Head Physio`,
/// `player-season-history` as `Player Season History`, `ca` as `CA`.
///
/// A name splits on the separators a save and a sheet use, and a word keeps its own
/// capitalisation where it has one: `FMRTE` stays `FMRTE` and `McDonald` stays `McDonald`.
pub fn label(field: &str) -> String {
    field
        .split(['_', '-', ' '])
        .filter(|word| !word.is_empty())
        .map(word)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A value as the window writes it, for the fields whose values are codes; every other field
/// keeps the value it was given, unchanged.
pub fn value(field: &str, raw: &str) -> String {
    if CODED_FIELDS.contains(&field) {
        label(raw)
    } else {
        raw.to_owned()
    }
}

/// One word of a name: a known acronym in capitals, a word that carries its own capital as it
/// stands, and anything else with its first letter raised.
fn word(word: &str) -> String {
    let lowercase = word.to_lowercase();
    if ACRONYMS.contains(&lowercase.as_str()) {
        return lowercase.to_uppercase();
    }
    if word.chars().skip(1).any(char::is_uppercase) {
        return word.to_owned();
    }
    let mut characters = word.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_name_reads_as_words() {
        assert_eq!(label("head_physio"), "Head Physio");
        assert_eq!(label("assistant_manager"), "Assistant Manager");
        assert_eq!(label("player-season-history"), "Player Season History");
        assert_eq!(label("player_season_stats"), "Player Season Stats");
        assert_eq!(label("name"), "Name");
        assert_eq!(label("Age"), "Age");
    }

    #[test]
    fn the_capitals_this_repository_uses_survive() {
        assert_eq!(label("ca"), "CA");
        assert_eq!(label("pa"), "PA");
        assert_eq!(label("uid"), "UID");
        assert_eq!(label("club_uid"), "Club UID");
        assert_eq!(label("nation_id"), "Nation ID");
        assert_eq!(label("CA"), "CA");
    }

    #[test]
    fn a_word_the_module_does_not_know_is_left_as_it_is() {
        // An acronym stays an acronym, and a name keeps its own capital.
        assert_eq!(label("FMRTE"), "FMRTE");
        assert_eq!(label("McDonald"), "McDonald");
        assert_eq!(label("does_not_mangle_FMRTE"), "Does Not Mangle FMRTE");
        assert_eq!(label(""), "");
        assert_eq!(label("__"), "");
    }

    #[test]
    fn a_coded_value_reads_as_words_and_every_other_value_is_untouched() {
        // The staff job labels `fm_core::staff` exports, and the season line kinds.
        assert_eq!(value("job", "assistant_manager"), "Assistant Manager");
        assert_eq!(value("job", "head_physio"), "Head Physio");
        assert_eq!(value("job", "director_of_football"), "Director Of Football");
        assert_eq!(value("job", "unknown"), "Unknown");
        assert_eq!(value("kind", "non_competitive"), "Non Competitive");
        assert_eq!(value("kind", "league"), "League");
        // A name, a number and a field with no rules attached come back unchanged.
        assert_eq!(value("name", "Ada Lovelace"), "Ada Lovelace");
        assert_eq!(value("age", "44"), "44");
        assert_eq!(value("kind", "League"), "League");
    }
}
