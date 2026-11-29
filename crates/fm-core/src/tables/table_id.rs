//! A table's identity, and the questions the registry asks of it.
//!
//! The same name string used to decide four different things in four places: whether the table
//! is ported (`IMPLEMENTED`), whether the read needs the competition-rules decode, whether it
//! carries a season, and how it projects columns. The answers now live here, beside the name, so
//! a mistyped string fails at the one place that knows the list instead of silently reading as
//! "not ported".

use super::{IMPLEMENTED, NOT_PORTED};

/// One of the tables this crate knows by name, ported or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableId(&'static str);

impl TableId {
    /// The table with this name, or `None` when this build has never heard of it.
    pub fn from_name(name: &str) -> Option<Self> {
        IMPLEMENTED
            .iter()
            .chain(NOT_PORTED.iter())
            .find(|&&known| known == name)
            .copied()
            .map(TableId)
    }

    pub fn as_str(self) -> &'static str {
        self.0
    }

    /// Whether this reader decodes the table natively.
    pub fn is_ported(self) -> bool {
        IMPLEMENTED.contains(&self.0)
    }

    /// Whether the table is the season history, the only one a season narrows.
    pub fn carries_season(self) -> bool {
        self.0 == "player-season-history"
    }

    /// Whether the read must turn on the competition-rules decode.
    pub fn needs_rules(self) -> bool {
        self.0 == "competition-rules"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_implemented_table_has_an_id() {
        for &name in IMPLEMENTED.iter().chain(NOT_PORTED.iter()) {
            let id = TableId::from_name(name).expect("a listed table has an id");
            assert_eq!(id.as_str(), name);
        }
        assert!(TableId::from_name("no-such-table").is_none());
    }

    #[test]
    fn only_the_history_table_carries_a_season() {
        let seasons: Vec<_> = IMPLEMENTED
            .iter()
            .filter(|name| TableId::from_name(name).is_some_and(TableId::carries_season))
            .copied()
            .collect();
        assert_eq!(seasons, ["player-season-history"]);
    }

    #[test]
    fn only_the_rules_table_needs_rules() {
        let rules: Vec<_> = IMPLEMENTED
            .iter()
            .filter(|name| TableId::from_name(name).is_some_and(TableId::needs_rules))
            .copied()
            .collect();
        assert_eq!(rules, ["competition-rules"]);
    }
}
