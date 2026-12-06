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

    /// Whether the active sort runs descending (`false` when unsorted or ascending).
    #[allow(dead_code)]
    pub fn is_descending(self) -> bool {
        self.column.is_some() && self.descending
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
        let positions: Vec<u32> = (0..indices.len() as u32).collect();
        let ordered = order_by_keys(&positions, Some(self), |pos, _| {
            SortKey::from_cell(keys[pos].as_deref())
        });
        ordered
            .into_iter()
            .map(|pos| indices[pos as usize])
            .collect()
    }
}

/// A typed sort key so columns compare numerically or as folded text with a strict weak ordering.
#[derive(Clone, Debug, PartialEq)]
pub enum SortKey {
    Number(f64),
    Text(String),
    Missing,
}

impl SortKey {
    /// Parse a rendered cell into a typed sort key: missing/dash cells become [`SortKey::Missing`],
    /// numeric/money/metric cells become [`SortKey::Number`], and all other text becomes
    /// [`SortKey::Text`].
    pub fn from_cell(text: Option<&str>) -> Self {
        let Some(text) = text else {
            return Self::Missing;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed == "—" {
            return Self::Missing;
        }
        if let Some(number) = parse_numeric(trimmed) {
            Self::Number(number)
        } else {
            Self::Text(trimmed.to_owned())
        }
    }
}

/// Precomputed sort key with text already case- and accent-folded so comparisons are `O(1)` in
/// folding work and strictly transitive.
enum PreparedKey {
    Number(f64),
    Text(String),
    Missing,
}

impl PreparedKey {
    fn from_sort_key(key: SortKey) -> Self {
        match key {
            SortKey::Number(n) if n.is_nan() => Self::Missing,
            SortKey::Number(n) => Self::Number(if n == 0.0 { 0.0 } else { n }),
            SortKey::Text(text) => Self::Text(crate::filters::fold(&text)),
            SortKey::Missing => Self::Missing,
        }
    }
}

/// Order `visible` row indices by precomputed [`SortKey`]s in `O(N)` key evaluations.
///
/// Guarantees a strict weak ordering (total transitivity, zero cycles):
/// - [`SortKey::Missing`] always sorts last in both ascending and descending directions.
/// - [`SortKey::Number`] always sorts before [`SortKey::Text`].
/// - Numbers compare via [`f64::total_cmp`]; text compares case- and accent-folded.
/// - Ties preserve the original order in `visible` (stable sort).
pub fn order_by_keys(
    visible: &[u32],
    sort: Option<Sort>,
    key_for: impl Fn(usize, usize) -> SortKey,
) -> Vec<u32> {
    let Some(sort) = sort else {
        return visible.to_vec();
    };
    let Some(column) = sort.column() else {
        return visible.to_vec();
    };
    let descending = sort.descending;
    let mut keyed: Vec<(u32, PreparedKey)> = visible
        .iter()
        .copied()
        .map(|row| {
            let key = PreparedKey::from_sort_key(key_for(row as usize, column));
            (row, key)
        })
        .collect();
    keyed.sort_by(|left, right| compare_prepared(&left.1, &right.1, descending));
    keyed.into_iter().map(|(row, _)| row).collect()
}

fn compare_prepared(left: &PreparedKey, right: &PreparedKey, descending: bool) -> Ordering {
    match (left, right) {
        (PreparedKey::Missing, PreparedKey::Missing) => Ordering::Equal,
        (PreparedKey::Missing, _) => Ordering::Greater,
        (_, PreparedKey::Missing) => Ordering::Less,
        (PreparedKey::Number(_), PreparedKey::Text(_)) => Ordering::Less,
        (PreparedKey::Text(_), PreparedKey::Number(_)) => Ordering::Greater,
        (PreparedKey::Number(a), PreparedKey::Number(b)) => {
            let ordering = a.total_cmp(b);
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        }
        (PreparedKey::Text(a), PreparedKey::Text(b)) => {
            let ordering = a.cmp(b);
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        }
    }
}

/// Parse integers, floats, and formatted money/metric strings into an `f64`.
///
/// Strips leading currency symbols (`€`, `£`, `$`), thousands-separator commas, outer spaces,
/// trailing wage periods (`/wk`, `/mo`, `/yr`), trailing `raw`/`EUR`/`GBP`/`USD`, unit suffixes
/// (`cm`, `m`, `%`), and compact magnitude suffixes (`K`, `M`, `B`).
///
/// Returns `None` for non-numeric strings such as club names (`"1860 München"`), dates
/// (`"2026-07-01"`), comma-separated lists (`"1, 2, 3"`), and special float literals (`"NaN"`).
pub fn parse_numeric(text: &str) -> Option<f64> {
    let mut s = text.trim();
    if s.is_empty() {
        return None;
    }

    let mut sign = 1.0_f64;
    let mut saw_sign = false;
    if let Some(rest) = s.strip_prefix('-') {
        sign = -1.0;
        saw_sign = true;
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix('+') {
        saw_sign = true;
        s = rest.trim_start();
    }

    let mut had_currency = false;
    if let Some(rest) = s.strip_prefix(['€', '£', '$']) {
        had_currency = true;
        s = rest.trim_start();
    }

    if !saw_sign {
        if let Some(rest) = s.strip_prefix('-') {
            sign = -1.0;
            s = rest.trim_start();
        } else if let Some(rest) = s.strip_prefix('+') {
            s = rest.trim_start();
        }
    }

    for period in ["/wk", "/mo", "/yr"] {
        if let Some(rest) = strip_ascii_suffix_ignore_case(s, period) {
            s = rest.trim_end();
            break;
        }
    }

    if let Some(rest) = strip_word_suffix_ignore_case(s, "raw") {
        s = rest.trim_end();
    } else {
        for code in ["EUR", "GBP", "USD"] {
            if let Some(rest) = strip_word_suffix_exact(s, code) {
                had_currency = true;
                s = rest.trim_end();
                break;
            }
        }
    }

    let mut multiplier = 1.0_f64;
    if let Some(rest) = s.strip_suffix('%') {
        s = rest.trim_end();
    } else if let Some(rest) = strip_ascii_suffix_ignore_case(s, "cm") {
        s = rest.trim_end();
    } else if !had_currency && let Some(rest) = s.strip_suffix(" m") {
        s = rest.trim_end();
    } else if let Some(rest) = s.strip_suffix(['K', 'k']) {
        multiplier = 1_000.0;
        s = rest.trim_end();
    } else if let Some(rest) = s.strip_suffix('M') {
        multiplier = 1_000_000.0;
        s = rest.trim_end();
    } else if let Some(rest) = s.strip_suffix('m') {
        if had_currency {
            multiplier = 1_000_000.0;
        }
        s = rest.trim_end();
    } else if let Some(rest) = s.strip_suffix(['B', 'b']) {
        multiplier = 1_000_000_000.0;
        s = rest.trim_end();
    }

    let core = parse_plain_decimal(s)?;
    let value = sign * core * multiplier;
    if !value.is_finite() {
        return None;
    }
    Some(if value == 0.0 { 0.0 } else { value })
}

fn strip_ascii_suffix_ignore_case<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    if s.len() < suffix.len() {
        return None;
    }
    let split = s.len() - suffix.len();
    if !s.is_char_boundary(split) {
        return None;
    }
    s[split..]
        .eq_ignore_ascii_case(suffix)
        .then_some(&s[..split])
}

fn strip_word_suffix_ignore_case<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let rest = strip_ascii_suffix_ignore_case(s, suffix)?;
    rest.ends_with(char::is_whitespace).then_some(rest)
}

fn strip_word_suffix_exact<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let rest = s.strip_suffix(suffix)?;
    rest.ends_with(char::is_whitespace).then_some(rest)
}

fn parse_plain_decimal(s: &str) -> Option<f64> {
    if s.is_empty() || s.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let (int_part, frac_part) = match s.split_once('.') {
        Some((int_part, frac_part)) => {
            if frac_part.contains('.') || frac_part.is_empty() {
                return None;
            }
            if !frac_part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (int_part, Some(frac_part))
        }
        None => (s, None),
    };
    if int_part.is_empty() {
        return None;
    }
    let clean_int = if int_part.contains(',') {
        let mut groups = int_part.split(',');
        let first = groups.next()?;
        if !(1..=3).contains(&first.len()) || !first.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let mut buf = String::with_capacity(int_part.len());
        buf.push_str(first);
        for group in groups {
            if group.len() != 3 || !group.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            buf.push_str(group);
        }
        buf
    } else {
        if !int_part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        int_part.to_owned()
    };

    let number = match frac_part {
        Some(frac) => format!("{clean_int}.{frac}"),
        None => clean_int,
    };
    number.parse::<f64>().ok()
}

/// Compare two values as a table writes them, the way `descending` asks for: as numbers where
/// both read as numbers — CA 9 before CA 10 rather than `"10"` before `"9"` — and otherwise by
/// their case- and accent-folded text, the folding the name search also uses.
///
/// A row with no value comes last in either direction, so an empty cell never leads a list and
/// a reader looking for the rows that *do* have a value finds them together.
#[allow(dead_code)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_numeric_handles_money_floats_units_and_rejects_non_numbers() {
        assert_eq!(parse_numeric("0"), Some(0.0));
        assert_eq!(parse_numeric(" 007 "), Some(7.0));
        assert_eq!(parse_numeric("-42"), Some(-42.0));
        assert_eq!(parse_numeric("7.4"), Some(7.4));
        assert_eq!(parse_numeric("10.0"), Some(10.0));
        assert_eq!(parse_numeric("€9,000"), Some(9_000.0));
        assert_eq!(parse_numeric("€100,000"), Some(100_000.0));
        assert_eq!(parse_numeric("-€500,000"), Some(-500_000.0));
        assert_eq!(parse_numeric("£1,234,567"), Some(1_234_567.0));
        assert_eq!(parse_numeric("$250/wk"), Some(250.0));
        assert_eq!(parse_numeric("€4,333/mo"), Some(4_333.0));
        assert_eq!(parse_numeric("52,000 raw/yr"), Some(52_000.0));
        assert_eq!(parse_numeric("12,345 raw"), Some(12_345.0));
        assert_eq!(parse_numeric("1,234,567 EUR"), Some(1_234_567.0));
        assert_eq!(parse_numeric("€1.5M"), Some(1_500_000.0));
        assert_eq!(parse_numeric("250K"), Some(250_000.0));
        assert_eq!(parse_numeric("1.2B"), Some(1_200_000_000.0));
        assert_eq!(parse_numeric("185 cm"), Some(185.0));
        assert_eq!(parse_numeric("105.0 m"), Some(105.0));
        assert_eq!(parse_numeric("85%"), Some(85.0));

        for non_numeric in [
            "",
            "   ",
            "—",
            "unavailable",
            "1860 München",
            "2026-07-01",
            "25/07/2028",
            "1, 2, 3",
            "3-5-2",
            "NaN",
            "inf",
            "€",
            "M",
        ] {
            assert_eq!(
                parse_numeric(non_numeric),
                None,
                "{non_numeric:?} should not parse as a number"
            );
        }
    }

    #[test]
    fn order_by_keys_sorts_formatted_money_floats_and_keeps_missing_last() {
        let asc = Sort::default().cycle(0);
        let desc = asc.cycle(0);

        let money = [
            Some(String::from("€100,000")),
            None,
            Some(String::from("€9,000")),
            Some(String::from("€1.5M")),
            Some(String::from("—")),
        ];
        let indices = [0, 1, 2, 3, 4];
        assert_eq!(asc.order(&indices, &money), [2, 0, 3, 1, 4]);
        assert_eq!(desc.order(&indices, &money), [3, 0, 2, 1, 4]);

        let floats = [
            Some(String::from("10.0")),
            Some(String::from("7.4")),
            None,
            Some(String::from("9.8")),
        ];
        assert_eq!(asc.order(&[0, 1, 2, 3], &floats), [1, 3, 0, 2]);
        assert_eq!(desc.order(&[0, 1, 2, 3], &floats), [0, 3, 1, 2]);
    }

    #[test]
    fn order_by_keys_is_strictly_transitive_across_mixed_numbers_text_and_missing() {
        let keys = [
            SortKey::Number(10.0),
            SortKey::Number(2.0),
            SortKey::Text(String::from("2026-07-01")),
            SortKey::Text(String::from("1860 München")),
            SortKey::Text(String::from("Benfica")),
            SortKey::Missing,
            SortKey::Number(f64::NAN),
            SortKey::Number(-5.0),
        ];
        let prepared: Vec<PreparedKey> = keys
            .iter()
            .cloned()
            .map(PreparedKey::from_sort_key)
            .collect();

        for descending in [false, true] {
            for a in &prepared {
                assert_eq!(compare_prepared(a, a, descending), Ordering::Equal);
                for b in &prepared {
                    assert_eq!(
                        compare_prepared(a, b, descending),
                        compare_prepared(b, a, descending).reverse()
                    );
                    for c in &prepared {
                        let ab = compare_prepared(a, b, descending);
                        let bc = compare_prepared(b, c, descending);
                        let ac = compare_prepared(a, c, descending);
                        if ab != Ordering::Greater && bc != Ordering::Greater {
                            assert_ne!(ac, Ordering::Greater, "transitivity violated");
                        }
                        if ab == Ordering::Less && bc == Ordering::Less {
                            assert_eq!(ac, Ordering::Less, "strict transitivity violated");
                        }
                    }
                }
            }
        }

        let visible: Vec<u32> = (0..keys.len() as u32).collect();
        let asc = Sort::default().cycle(0);
        let desc = asc.cycle(0);

        let ordered_asc = order_by_keys(&visible, Some(asc), |row, _| keys[row].clone());
        // Numbers asc (-5, 2, 10), then text asc ("1860 munchen", "2026-07-01", "benfica"),
        // then missing in original order (5, 6).
        assert_eq!(ordered_asc, [7, 1, 0, 3, 2, 4, 5, 6]);

        let ordered_desc = order_by_keys(&visible, Some(desc), |row, _| keys[row].clone());
        // Numbers desc (10, 2, -5), then text desc ("benfica", "2026-07-01", "1860 munchen"),
        // then missing STILL last in original order (5, 6).
        assert_eq!(ordered_desc, [0, 1, 7, 4, 2, 3, 5, 6]);
    }

    #[test]
    fn order_by_keys_evaluates_each_row_key_once() {
        use std::cell::Cell;

        let calls = Cell::new(0usize);
        let visible: Vec<u32> = (0..64).collect();
        let asc = Sort::default().cycle(2);
        let ordered = order_by_keys(&visible, Some(asc), |row, col| {
            assert_eq!(col, 2);
            calls.set(calls.get() + 1);
            SortKey::Number((64 - row) as f64)
        });
        assert_eq!(calls.get(), visible.len());
        assert_eq!(ordered.first(), Some(&63));
        assert_eq!(ordered.last(), Some(&0));
    }
}
