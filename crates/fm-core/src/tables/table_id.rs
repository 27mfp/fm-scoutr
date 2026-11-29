//! A table's identity, and the questions the registry asks of it.
//!
//! The same name string used to decide four different things in four places: whether the table
//! is ported (`IMPLEMENTED`), whether the read needs the competition-rules decode, whether it
//! carries a season, and how it projects columns. The answers now live here, beside the name, so
//! a mistyped string fails at the one place that knows the list instead of silently reading as
//! "not ported".

use super::{IMPLEMENTED, NOT_PORTED};

/// How a table's rows are shaped for the catalog: whole JSON rows, or the projected player and
/// season batches that carry their columns instead of asking SQLite to parse JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Players,
    SeasonHistory,
    SeasonStats,
    Rows,
}

/// One of the tables this crate knows by name, ported or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableId {
    name: &'static str,
    ported: bool,
}

impl TableId {
    /// The table with this name, or `None` when this build has never heard of it.
    pub fn from_name(name: &str) -> Option<Self> {
        if let Some(&known) = IMPLEMENTED.iter().find(|&&known| known == name) {
            return Some(Self {
                name: known,
                ported: true,
            });
        }
        NOT_PORTED
            .iter()
            .find(|&&known| known == name)
            .copied()
            .map(|known| Self {
                name: known,
                ported: false,
            })
    }

    pub fn as_str(self) -> &'static str {
        self.name
    }

    /// Whether this reader decodes the table natively.
    pub fn is_ported(self) -> bool {
        self.ported
    }

    /// Whether the table is the season history, the only one a season narrows.
    pub fn carries_season(self) -> bool {
        self.name == "player-season-history"
    }

    /// Whether the read must turn on the competition-rules decode.
    pub fn needs_rules(self) -> bool {
        self.name == "competition-rules"
    }

    /// How this table's rows are projected for the catalog.
    pub fn projection(self) -> Projection {
        match self.name {
            "players" => Projection::Players,
            "player-season-history" => Projection::SeasonHistory,
            "player-season-stats" => Projection::SeasonStats,
            _ => Projection::Rows,
        }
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
    fn the_projection_says_which_tables_are_special() {
        let projection = |name: &str| TableId::from_name(name).map(TableId::projection);
        assert_eq!(projection("players"), Some(Projection::Players));
        assert_eq!(
            projection("player-season-history"),
            Some(Projection::SeasonHistory)
        );
        assert_eq!(
            projection("player-season-stats"),
            Some(Projection::SeasonStats)
        );
        assert_eq!(projection("clubs"), Some(Projection::Rows));
        assert_eq!(projection("no-such-table"), None);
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
