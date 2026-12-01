//! What the window shows for a nation.
//!
//! **No save holds a nation name**, and the window has no name list to look one up in. A nation
//! field holds the nation's position in the save's own `nations` table, which only the game's
//! installed database turns into a name (see `fm_core::tables::nations`). Until a name map exists
//! — the way `names.csv` supplies competition names — every view shows the id and says what it
//! is, rather than guessing. Clubs uses this now; any other view that shows a nation, such as the
//! player drawer, should ask here so a later name map changes every view at once.

/// Why a nation shows as a number, for a tooltip beside it.
pub(crate) const UNNAMED: &str = "The save stores no nation names. This is the nation's position \
     in the save's own nations table, the same number every table in this save uses for it.";

/// A nation as a view shows it: its text and the note that explains it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NationLabel {
    pub text: String,
    pub note: &'static str,
}

/// The label for a nation field: the id, or a dash where the save records none.
#[allow(dead_code)] // The player drawer is the next caller; Clubs reads its column as text.
pub(crate) fn label(nation_id: Option<i64>) -> NationLabel {
    NationLabel {
        text: nation_id.map_or_else(|| String::from("—"), |id| id.to_string()),
        note: UNNAMED,
    }
}

/// The note for a column header that holds a nation, if it does.
pub(crate) fn column_note(header: &str) -> Option<&'static str> {
    matches!(header, "Nation" | "Nation id").then_some(UNNAMED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nation_shows_its_id_and_says_why() {
        assert_eq!(label(Some(42)).text, "42");
        assert_eq!(label(None).text, "—");
        assert_eq!(label(Some(42)).note, UNNAMED);
        assert_eq!(column_note("Nation id"), Some(UNNAMED));
        assert_eq!(column_note("Reputation"), None);
    }
}
