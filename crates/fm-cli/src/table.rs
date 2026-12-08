//! Aligned text tables for `--text` and for listings printed to a terminal: for reading, where
//! tab-separated lines, JSON lines and CSV are for other programs.

use std::borrow::Cow;
use std::io::IsTerminal;

/// Whether stdout is a terminal, where a listing prints as an aligned table rather than as
/// tab-separated lines.
pub(super) fn stdout_is_terminal() -> bool {
    std::io::stdout().is_terminal()
}

/// A listing's lines: an aligned table when `aligned`, otherwise one tab-separated line per row
/// with no header, a missing value `-`, the form scripts read.
pub(super) fn emit(columns: &[Column], rows: &[Vec<Option<String>>], aligned: bool) -> Vec<String> {
    if aligned {
        return render(columns, rows);
    }
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|cell| cell.as_deref().unwrap_or("-"))
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect()
}

/// Print a listing: a styled table when `aligned`, otherwise its tab-separated lines.
pub(super) fn print_listing(columns: &[Column], rows: &[Vec<Option<String>>], aligned: bool) {
    let lines = emit(columns, rows, aligned);
    let lines = if aligned {
        super::style::table(lines, super::style::out())
    } else {
        lines
    };
    for line in lines {
        println!("{line}");
    }
}

/// Print a table from `render`, its header bold and its rule dim on a colour terminal.
pub(super) fn print(lines: Vec<String>) {
    for line in super::style::table(lines, super::style::out()) {
        println!("{line}");
    }
}

/// A whole number with its thousands grouped, `60,784,545`, for a table read by eye.
pub(super) fn grouped(number: i64) -> String {
    let digits = number.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if number < 0 {
        out.push('-');
    }
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// A path as a terminal table shows it: whole, so it can be pasted, with the home folder as `~`.
pub(super) fn home_relative(path: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    shorten(path, &home)
}

fn shorten(path: &str, home: &str) -> String {
    let home = home.trim_end_matches('/');
    match path.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
            format!("~{rest}")
        }
        _ => path.to_owned(),
    }
}

/// One column: its header, the most characters a cell keeps, and whether it holds numbers,
/// which align right.
pub(super) struct Column {
    pub(super) header: Cow<'static, str>,
    pub(super) max: usize,
    pub(super) numeric: bool,
}

impl Column {
    pub(super) const fn text(header: &'static str, max: usize) -> Self {
        Self {
            header: Cow::Borrowed(header),
            max,
            numeric: false,
        }
    }

    /// A text column whose header is only known at run time.
    pub(super) fn text_named(header: String, max: usize) -> Self {
        Self {
            header: Cow::Owned(header),
            max,
            numeric: false,
        }
    }

    pub(super) const fn number(header: &'static str) -> Self {
        Self {
            header: Cow::Borrowed(header),
            max: usize::MAX,
            numeric: true,
        }
    }
}

/// A cell cut to `max` characters, the last one an ellipsis when it was cut.
fn clipped(cell: &str, max: usize) -> String {
    if cell.chars().count() <= max {
        return cell.to_owned();
    }
    let mut kept: String = cell.chars().take(max.saturating_sub(1)).collect();
    kept.push('…');
    kept
}

/// The header, a rule and every row, each column as wide as its widest cell, separated by two
/// spaces. A missing value is `-`.
pub(super) fn render(columns: &[Column], rows: &[Vec<Option<String>>]) -> Vec<String> {
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            columns
                .iter()
                .zip(row)
                .map(|(column, cell)| clipped(cell.as_deref().unwrap_or("-"), column.max))
                .collect()
        })
        .collect();
    let widths: Vec<usize> = columns
        .iter()
        .enumerate()
        .map(|(at, column)| {
            cells
                .iter()
                .map(|row| row[at].chars().count())
                .chain([column.header.chars().count()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |row: &[String]| {
        let mut out = String::new();
        for (at, (column, cell)) in columns.iter().zip(row).enumerate() {
            if at > 0 {
                out.push_str("  ");
            }
            let pad = " ".repeat(widths[at] - cell.chars().count());
            if column.numeric {
                out.push_str(&pad);
                out.push_str(cell);
            } else {
                out.push_str(cell);
                if at + 1 < columns.len() {
                    out.push_str(&pad);
                }
            }
        }
        out.truncate(out.trim_end().len());
        out
    };
    let headers: Vec<String> = columns
        .iter()
        .map(|column| column.header.to_string())
        .collect();
    // The last column is never padded, so its rule may stop short of a long cell rather than
    // wrap the terminal for a path.
    let rule: Vec<String> = widths
        .iter()
        .enumerate()
        .map(|(at, width)| {
            let last = at + 1 == widths.len() && !columns[at].numeric;
            "-".repeat(if last { (*width).min(60) } else { *width })
        })
        .collect();
    let mut lines = vec![line(&headers), line(&rule)];
    lines.extend(cells.iter().map(|row| line(row)));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_align_numbers_right_and_clip_long_text() {
        let columns = [Column::text("Name", 6), Column::number("CA")];
        let rows = vec![
            vec![Some("Ana".to_owned()), Some("150".to_owned())],
            vec![Some("Bernardo Silva".to_owned()), None],
        ];
        assert_eq!(
            render(&columns, &rows),
            ["Name     CA", "------  ---", "Ana     150", "Berna…    -"]
        );
    }

    #[test]
    fn piped_rows_stay_tab_separated_with_no_header() {
        let columns = [Column::text("Name", 6), Column::number("CA")];
        let rows = vec![vec![Some("Bernardo Silva".to_owned()), None]];
        assert_eq!(emit(&columns, &rows, false), ["Bernardo Silva\t-"]);
        assert_eq!(emit(&columns, &rows, true).len(), 3);
    }

    #[test]
    fn thousands_are_grouped_with_the_sign_in_front() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(-29_869_583), "-29,869,583");
        assert_eq!(grouped(i64::MIN), "-9,223,372,036,854,775,808");
    }

    #[test]
    fn a_path_under_home_starts_with_a_tilde() {
        assert_eq!(shorten("/home/a/Games/x.fm", "/home/a"), "~/Games/x.fm");
        assert_eq!(shorten("/home/ab/x.fm", "/home/a"), "/home/ab/x.fm");
        assert_eq!(shorten("/srv/x.fm", ""), "/srv/x.fm");
    }

    #[test]
    fn accented_names_are_measured_in_characters() {
        let columns = [Column::text("Name", 20), Column::number("N")];
        let rows = vec![
            vec![Some("João".to_owned()), Some("1".to_owned())],
            vec![Some("Joao".to_owned()), Some("2".to_owned())],
        ];
        let lines = render(&columns, &rows);
        assert_eq!(lines[2].chars().count(), lines[3].chars().count());
    }
}
