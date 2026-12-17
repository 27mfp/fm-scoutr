//! The map from a competition's editor database id to its name.
//!
//! Ported from `fmsave`'s `name_maps.py`, quirks included. **No save holds a competition name**:
//! the game renders them from its own installed database, so every reader that shows a
//! competition name needs one supplied from outside — a two-column CSV of `database_id,name`.
//! The map is keyed on the **database** id and never on the save's stage-space competition id,
//! which differs between saves and between databases.
//!
//! The file rules are the reference's:
//!
//! - a first row whose first cell is not a whole number is taken for a header and skipped;
//! - blank lines are skipped, and surrounding whitespace is stripped from both cells;
//! - a byte order mark at the head of the file, which Excel writes when it saves "CSV UTF-8",
//!   is ignored;
//! - quoted cells are read the way any spreadsheet writes them, so a name holding a comma sits
//!   in quotes rather than spreading across cells;
//! - a row is exactly two cells wide, because a third cell leaves the row ambiguous;
//! - one id may be listed twice under the same name, but two different names for one id are a
//!   contradiction and are refused rather than resolved by guessing.
//!
//! Every error names the file and never the folder holding it, so a message pasted into a bug
//! report carries no part of the reader's directory layout.

use std::collections::HashMap;
use std::path::Path;

use crate::container::{Error, Result};

/// The competition names a reader supplied, keyed by editor database id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompetitionNames {
    names: HashMap<u32, String>,
}

impl CompetitionNames {
    /// The names a two-column `database_id,name` CSV holds.
    pub fn read(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let file_name = display_name(path);
        let bytes = std::fs::read(path).map_err(|error| {
            Error::Io(std::io::Error::new(
                error.kind(),
                format!("{file_name}: {error}"),
            ))
        })?;
        let text = std::str::from_utf8(&bytes).map_err(|_| {
            Error::Corrupt(format!(
                "{file_name} is not UTF-8 text; save it as CSV UTF-8 and try again"
            ))
        })?;
        Self::parse(text, &file_name)
    }

    /// The names these rows hold, with `file_name` naming the source in every error.
    pub fn parse(text: &str, file_name: &str) -> Result<Self> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut names = HashMap::new();
        let mut first_row = true;
        for (line_number, cells) in rows(text) {
            if cells.iter().all(|cell| cell.trim().is_empty()) {
                continue;
            }
            let first_cell = cells[0].trim();
            if first_row {
                first_row = false;
                if parse_database_id(first_cell).is_none() {
                    continue;
                }
            }
            if cells.len() != 2 {
                let hint = if cells.len() > 2 {
                    "; put quotes around a name that holds a comma"
                } else {
                    ""
                };
                return Err(Error::Corrupt(format!(
                    "{file_name} line {line_number}: expected 2 columns, found {}{hint}",
                    cells.len()
                )));
            }
            let Some(database_id) = parse_database_id(first_cell) else {
                return Err(Error::Corrupt(format!(
                    "{file_name} line {line_number}: {first_cell:?} is not a competition database id"
                )));
            };
            let name = cells[1].trim();
            if name.is_empty() {
                return Err(Error::Corrupt(format!(
                    "{file_name} line {line_number}: the name is empty"
                )));
            }
            match names.get(&database_id) {
                Some(listed) if listed != name => {
                    return Err(Error::Corrupt(format!(
                        "{file_name} line {line_number}: database id {database_id} is listed twice"
                    )));
                }
                _ => {
                    names.insert(database_id, name.to_string());
                }
            }
        }
        Ok(Self { names })
    }

    /// The name a database id is listed under, if it is listed at all.
    pub fn name(&self, database_id: u32) -> Option<&str> {
        self.names.get(&database_id).map(String::as_str)
    }

    /// Every editor database ID with this exact name (case-insensitive).
    /// Names need not be unique across nations, divisions or genders.
    pub fn matching_ids(&self, name: &str) -> impl Iterator<Item = u32> + '_ {
        let name = name.trim().to_lowercase();
        self.names
            .iter()
            .filter_map(move |(&id, listed)| (listed.to_lowercase() == name).then_some(id))
    }

    /// How many ids the map names.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

/// A path's own file name, which is all an error may name.
fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "the given file".to_string())
}

/// The cell as a database id, or None when it is not one.
///
/// Only plain ASCII digits count: `u32::from_str` also reads a sign and underscore separators,
/// none of which a spreadsheet writes into an id column.
fn parse_database_id(cell: &str) -> Option<u32> {
    if cell.is_empty() || !cell.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    cell.parse().ok()
}

/// The cells of every record, with the line each record ended on.
///
/// A quoted cell may hold commas, doubled quotes and newlines, which is why this is a small
/// state machine rather than a split on commas.
fn rows(text: &str) -> Vec<(usize, Vec<String>)> {
    let mut records = Vec::new();
    let mut cells: Vec<String> = vec![String::new()];
    let mut line = 1usize;
    let mut started = false;
    let mut in_quotes = false;
    let mut closed_quotes = false;
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        started = true;
        if in_quotes {
            match character {
                '"' if characters.peek() == Some(&'"') => {
                    characters.next();
                    cells.last_mut().expect("a cell").push('"');
                }
                '"' => {
                    in_quotes = false;
                    closed_quotes = true;
                }
                '\n' => {
                    line += 1;
                    cells.last_mut().expect("a cell").push('\n');
                }
                character => cells.last_mut().expect("a cell").push(character),
            }
            continue;
        }
        match character {
            ',' => {
                cells.push(String::new());
                closed_quotes = false;
            }
            '\n' => {
                records.push((line, std::mem::take(&mut cells)));
                cells = vec![String::new()];
                closed_quotes = false;
                line += 1;
                started = false;
            }
            '\r' => {
                // A `\r\n` pair ends one record, on the `\n` the next pass reads.
                if characters.peek() == Some(&'\n') {
                    continue;
                }
                records.push((line, std::mem::take(&mut cells)));
                cells = vec![String::new()];
                closed_quotes = false;
                line += 1;
                started = false;
            }
            '"' if cells.last().is_some_and(|cell| cell.is_empty()) && !closed_quotes => {
                in_quotes = true;
            }
            character => cells.last_mut().expect("a cell").push(character),
        }
    }
    if started {
        records.push((line, cells));
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<CompetitionNames> {
        CompetitionNames::parse(text, "names.csv")
    }

    #[test]
    fn a_header_is_skipped_and_whitespace_is_stripped() {
        let names = parse("database_id, name\n 100 , Premier League \n200,La Liga\n").unwrap();
        assert_eq!(names.len(), 2);
        assert_eq!(names.name(100), Some("Premier League"));
        assert_eq!(names.name(200), Some("La Liga"));
        assert_eq!(names.name(300), None);
    }

    #[test]
    fn a_map_with_no_header_still_reads() {
        let names = parse("100,One\n\n200,Two\n").unwrap();
        assert_eq!(names.len(), 2);
    }

    #[test]
    fn a_name_in_quotes_holds_its_comma_and_a_doubled_quote_is_one_quote() {
        let names = parse("100,\"Cup, The \"\"Big\"\" One\"\n").unwrap();
        assert_eq!(names.name(100), Some("Cup, The \"Big\" One"));
    }

    #[test]
    fn a_byte_order_mark_is_ignored() {
        let names = parse("\u{feff}100,One\n").unwrap();
        assert_eq!(names.name(100), Some("One"));
    }

    #[test]
    fn one_id_may_repeat_under_one_name_but_not_two() {
        assert!(parse("100,One\n100,One\n").is_ok());
        let error = parse("100,One\n100,Two\n").unwrap_err().to_string();
        assert!(error.contains("line 2"), "{error}");
        assert!(error.contains("listed twice"), "{error}");
    }

    #[test]
    fn a_malformed_row_names_its_line() {
        let error = parse("100,One,Extra\n").unwrap_err().to_string();
        assert!(error.contains("names.csv line 1"), "{error}");
        let error = parse("100,One\nHalf,Two\n").unwrap_err().to_string();
        assert!(error.contains("line 2"), "{error}");
        let error = parse("100,   \n").unwrap_err().to_string();
        assert!(error.contains("the name is empty"), "{error}");
        // A sign or an underscore is not an id a spreadsheet wrote. On a first row it reads as
        // a header, which is what the reference does with any first cell that is not an id.
        assert!(parse("100,One\n-100,Two\n").is_err());
        assert!(parse("100,One\n1_00,Two\n").is_err());
    }
}
