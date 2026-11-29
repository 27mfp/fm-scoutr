//! Which column a table is ordered by, and the comparison behind it.

use std::cmp::Ordering;

/// Which column a table is ordered by, and which way it runs.
///
/// A header click walks one column through the three: the table's own order, then ascending,
/// then descending, then the table's own order again. The state belongs to the pane — the
/// delegate of a virtualized table, the [`TablesView`] of the list — so a filter change keeps
/// the order while a new row set, which rebuilds that state, starts from the table's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sort {
    column: Option<usize>,
    descending: bool,
}

impl Sort {
    /// The column the list is ordered by, or `None` when it stands in the table's own order.
    pub fn column(self) -> Option<usize> {
        self.column
    }

    /// What a click on one header asks for: a new column sorted ascending, the column already
    /// sorted the other way round, and the table's own order once both directions are spent.
    pub fn cycle(self, column: usize) -> Self {
        match (self.column == Some(column), self.descending) {
            (false, _) => Self {
                column: Some(column),
                descending: false,
            },
            (true, false) => Self {
                column: Some(column),
                descending: true,
            },
            (true, true) => Self::default(),
        }
    }

    /// A column's header as the window writes it: the column's name, and an arrow where it
    /// stands. A column holding no sort is named plainly, so one arrow in a header row says
    /// which column the order follows.
    pub fn heading(self, column: usize, name: &str) -> String {
        match self.arrow(column) {
            Some(arrow) => format!("{name} {arrow}"),
            None => name.to_owned(),
        }
    }

    /// The arrow a column's header carries: `Some("▲")` ascending, `Some("▼")` descending,
    /// `None` for a column the order does not follow.
    pub fn arrow(self, column: usize) -> Option<&'static str> {
        match (self.column == Some(column), self.descending) {
            (false, _) => None,
            (true, false) => Some("▲"),
            (true, true) => Some("▼"),
        }
    }

    /// The rows one table already holds, in the order this sort asks for — no query and no
    /// read: `indices` is the pane's own filtered list, and `keys` holds one key per index,
    /// aligned with it, `None` where the row has no value in the column.
    ///
    /// The sort is stable, so two rows with the same value keep the table's own order whichever
    /// way the column runs.
    pub fn order<Index: Copy>(self, indices: &[Index], keys: &[Option<String>]) -> Vec<Index> {
        if self.column.is_none() {
            return indices.to_vec();
        }
        debug_assert_eq!(
            indices.len(),
            keys.len(),
            "a sort needs one key per row it orders"
        );
        let mut ordered: Vec<(Index, Option<&str>)> = indices
            .iter()
            .copied()
            .zip(keys.iter().map(Option::as_deref))
            .collect();
        ordered.sort_by(|left, right| compare_cells(left.1, right.1, self.descending));
        ordered.into_iter().map(|(index, _)| index).collect()
    }
}

/// Compare two values as a table writes them, the way `descending` asks for: as numbers where
/// both read as numbers — CA 9 before CA 10 rather than `"10"` before `"9"` — and otherwise by
/// their case- and accent-folded text, the folding the name search also uses.
///
/// A row with no value comes last in either direction, so an empty cell never leads a list and
/// a reader looking for the rows that *do* have a value finds them together.
pub fn compare_cells(left: Option<&str>, right: Option<&str>, descending: bool) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => {
            let ordering = compare_values(left, right);
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Two values as one table compares them.
fn compare_values(left: &str, right: &str) -> Ordering {
    match (whole_number(left), whole_number(right)) {
        (Some(left), Some(right)) => left.cmp(&right),
        _ => crate::filters::fold(left).cmp(&crate::filters::fold(right)),
    }
}

/// A cell read as a whole number, which is what makes a numeric column sort numerically. Text
/// that is not entirely a number is not a number here: `12 cm` and an empty cell stay text.
fn whole_number(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}
