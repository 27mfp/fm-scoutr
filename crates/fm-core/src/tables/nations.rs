//! The `nations` table: every nation the save holds, and the id the game's own database uses.
//!
//! Ported from `fmsave`'s `readers/nations.py`, quirks included. A nation field in any other
//! table of this save holds a **position in this table**, counted from zero, not the nation's id
//! in the game's installed database, so those fields mean nothing until this table says which
//! database id each position stands for. The save stores no nation names, so the database id is
//! also the only thing an outside name list can be joined on.
//!
//! The table is a u32 row count, a zero byte, then that many records back to back, each one
//! closed by three words: the record's own position, its database id, and a third word that
//! repeats that id on every save measured. Many other tables in `game_db` close their records
//! with headers of the same shape and open with the same count and zero byte, so the closing
//! headers do not identify this table on their own. What does is the **walk**: a candidate is
//! believed only when every record steps cleanly onto the next, each closing header holds its
//! own position, and every database id is in range and distinct. A walk is also what puts each
//! closing header at its own record's end, since a record can hold a run of bytes shaped
//! exactly like another row's closing header, which a search for those headers alone would read
//! as the row it names.
//!
//! Every place holding the row count, the zero byte and the opening byte together is a
//! candidate and is walked in full, and only a unique walk yields rows. With none, or with more
//! than one, this reader reports an error rather than a table: an empty nations table could not
//! be told apart from a save that has no nations, and rows from a table that may be the wrong
//! one are worse than no rows at all. The reference raises the same failure on FM27 through its
//! checks.
//!
//! The count's own value is what finds the table, so this reader only ever finds a table of
//! exactly the size its layout names; `row_count` is a layout field, never a value read from the
//! section. The third closing word ships only as a count in the report, because nothing has
//! shown what a disagreement with it would mean.

use std::collections::HashSet;
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, u16_at, u32_at};
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::json;
use crate::layouts::{NationTableLayout, fm26, fm27};
use crate::scan::for_each_match;

/// The u32 row count and the zero byte in front of the first record.
const TABLE_HEAD_BYTES: i64 = 5;
/// The record's own position, its database id and the word that repeats it.
const CLOSING_HEADER_BYTES: i64 = 12;

/// One row of the nation table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nation {
    /// The save-local nation id, counted from zero. Every other table's nation field holds
    /// this value.
    pub nation_id: u32,
    /// The nation's id in the game's installed database, which is what a name list is keyed
    /// on and the same on every save that shares a database.
    pub database_id: u32,
}

impl Nation {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Nation`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(48);
        json::object(&mut out, |out| {
            out.number("nation_id", u64::from(self.nation_id));
            out.number("database_id", u64::from(self.database_id));
        });
        out
    }
}

/// The nation table of one save.
pub struct NationTable {
    pub nations: Vec<Nation>,
    /// How many places in the section held the row count, zero byte and opening byte together.
    pub candidates: u32,
    /// How many rows repeat their database id in the closing header's third word.
    pub database_id_copies: u32,
    pub section_ms: f64,
    pub scan_ms: f64,
}

impl NationTable {
    /// Every row's JSON line, in nation id order.
    pub fn json_lines(&self) -> Vec<String> {
        self.nations.iter().map(Nation::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        format!(
            "{} nations ({} database id copies) in {:.1} ms: scan {:.1} ms (game_db section \
             {:.1} ms), {} candidate(s) and 1 whole table",
            self.nations.len(),
            self.database_id_copies,
            self.section_ms + self.scan_ms,
            self.scan_ms,
            self.section_ms,
            self.candidates,
        )
    }
}

/// The nation layout of a game edition, or None for an edition this reader does not carry.
pub fn nation_layout(major: u16) -> Option<&'static NationTableLayout> {
    match major {
        26 => Some(&fm26::NATION_TABLE),
        27 => Some(&fm27::NATION_TABLE),
        _ => None,
    }
}

/// The nation layout of the save's game, or the error `fm` reports when it carries none.
pub fn nation_layout_for(info: &SaveInfo) -> Result<&'static NationTableLayout> {
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(nation_layout)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no nation layout for",
                info.game
            ))
        })
}

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("game_db: {message}"))
}

/// One walked row: its database id, and the third word of its closing header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WalkedRow {
    database_id: u32,
    third_word: u32,
}

/// Every candidate in the section, and the rows of each candidate that walked whole.
struct LocatedTable {
    candidates: u32,
    tables: Vec<Vec<WalkedRow>>,
}

/// The layout's table head: the row count, a zero byte, then the record's opening byte.
fn table_pattern(layout: &NationTableLayout) -> Vec<u8> {
    let mut pattern = Vec::with_capacity(TABLE_HEAD_BYTES as usize + 1);
    pattern.extend_from_slice(&(layout.row_count as u32).to_le_bytes());
    pattern.push(0);
    pattern.push(layout.record_opening_byte as u8);
    pattern
}

/// The byte a step's entry count occupies, or None for a width no walk can read.
fn count_width(layout: &NationTableLayout, at: usize) -> Option<i64> {
    match layout.record_steps[at].count_bytes {
        0 | 1 | 2 | 4 => Some(layout.record_steps[at].count_bytes),
        _ => None,
    }
}

/// Why this layout cannot be walked, or None when every field of it is one the walk honours.
///
/// These are the reference's own preconditions, reported rather than stepped over: a
/// checked-in layout satisfies all of them, so a message here only ever comes from a
/// hand-written one, where stepping over a count read at the wrong width would misalign every
/// record after it instead of saying the layout is wrong.
fn layout_problem(layout: &NationTableLayout) -> Option<String> {
    if layout.row_count <= 0 || layout.row_count > i64::from(u32::MAX) {
        return Some(format!(
            "the nation table's row count {} is not a positive u32",
            layout.row_count
        ));
    }
    if !(0..=0xFF).contains(&layout.record_opening_byte) {
        return Some(format!(
            "the opening byte {} is not a byte",
            layout.record_opening_byte
        ));
    }
    for (at, step) in layout.record_steps.iter().enumerate() {
        if count_width(layout, at).is_none() {
            return Some(format!(
                "step {at}'s count is {} bytes wide, not 0, 1, 2 or 4",
                step.count_bytes
            ));
        }
        if step.lead_bytes < 0 || step.strings < 0 || step.tail_bytes < 0 {
            return Some(format!(
                "step {at} walks a negative number of bytes or strings"
            ));
        }
    }
    let (lowest, highest) = layout.database_id_range;
    if highest < lowest {
        return Some(format!(
            "the database id range runs from {lowest} down to {highest}"
        ));
    }
    None
}

/// Where the record at `record_start` ends and its closing header begins.
///
/// None when the record does not open with the layout's opening byte, a count or a string
/// length lies past the end of the section or over the layout's ceiling, or the steps run past
/// the end. The walk never guesses at a length it could not read: a record whose shape it
/// cannot follow is not this table's, and stepping past it would misread every record after it.
fn closing_header_at(buf: &[u8], record_start: i64, layout: &NationTableLayout) -> Option<i64> {
    if i64::from(byte_at(buf, record_start)?) != layout.record_opening_byte {
        return None;
    }
    let end = buf.len() as i64;
    let mut position = record_start + 1;
    for at in 0..layout.record_steps.len() {
        let step = &layout.record_steps[at];
        let entries = match count_width(layout, at)? {
            0 => 1,
            1 => i64::from(byte_at(buf, position)?),
            2 => i64::from(u16_at(buf, position)?),
            _ => i64::from(u32_at(buf, position)?),
        };
        if step.count_bytes != 0 {
            if entries > layout.max_entries {
                return None;
            }
            position += step.count_bytes;
        }
        if step.strings == 0 {
            position += entries * (step.lead_bytes + step.tail_bytes);
        } else {
            for _ in 0..entries {
                position += step.lead_bytes;
                for _ in 0..step.strings {
                    let length = i64::from(u32_at(buf, position)?);
                    if length > layout.max_string_bytes {
                        return None;
                    }
                    position += 4 + length;
                }
                position += step.tail_bytes;
            }
        }
        if position > end {
            return None;
        }
    }
    Some(position)
}

/// Every row of the table whose first record starts at `records_start`, in table order.
///
/// None unless every record walks, every closing header holds its own row position, and every
/// database id is inside the layout's range and distinct from the ones before it.
fn walk_table(
    buf: &[u8],
    records_start: i64,
    layout: &NationTableLayout,
) -> Option<Vec<WalkedRow>> {
    let end = buf.len() as i64;
    let (lowest, highest) = layout.database_id_range;
    let rows_wanted = usize::try_from(layout.row_count).ok()?;
    let mut rows = Vec::with_capacity(rows_wanted);
    let mut seen: HashSet<u32> = HashSet::with_capacity(rows_wanted);
    let mut position = records_start;
    for row_position in 0..layout.row_count {
        let header_at = closing_header_at(buf, position, layout)?;
        if header_at + CLOSING_HEADER_BYTES > end {
            return None;
        }
        let stored_position = u32_at(buf, header_at)?;
        let database_id = u32_at(buf, header_at + 4)?;
        let third_word = u32_at(buf, header_at + 8)?;
        if i64::from(stored_position) != row_position {
            return None;
        }
        if i64::from(database_id) < lowest || i64::from(database_id) > highest {
            return None;
        }
        if !seen.insert(database_id) {
            return None;
        }
        rows.push(WalkedRow {
            database_id,
            third_word,
        });
        position = header_at + CLOSING_HEADER_BYTES;
    }
    Some(rows)
}

/// Walk every candidate table in the section.
fn locate_table(game_db: &[u8], layout: &NationTableLayout) -> LocatedTable {
    let pattern = table_pattern(layout);
    let mut candidates = 0;
    let mut tables = Vec::new();
    // A table start whose count bytes could begin again inside itself would hide the second
    // candidate if the search stepped past the whole match, so every start is reported and
    // each one is walked.
    for_each_match(game_db, &pattern, 0, game_db.len(), &mut |at| {
        candidates += 1;
        if let Some(rows) = walk_table(game_db, at as i64 + TABLE_HEAD_BYTES, layout) {
            tables.push(rows);
        }
        true
    });
    LocatedTable { candidates, tables }
}

/// Read the nations table of one save.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<NationTable> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<NationTable> {
    let layout = nation_layout_for(session.info)?;
    if let Some(problem) = layout_problem(layout) {
        return Err(layout_mismatch(problem));
    }
    let database = session.game_db()?;
    let section_ms = database.elapsed_ms;
    let game_db = database.bytes.as_slice();
    let started = Instant::now();
    let mut located = locate_table(game_db, layout);
    let scan_ms = started.elapsed().as_secs_f64() * 1000.0;
    let tables = located.tables.len();
    if tables != 1 {
        return Err(layout_mismatch(format!(
            "{} place(s) hold the nation table's count and opening byte and {tables} of them \
             walk a whole table, so no nation id in this save can be trusted",
            located.candidates
        )));
    }
    let rows = located
        .tables
        .pop()
        .expect("exactly one walked table was counted");
    let database_id_copies = rows
        .iter()
        .filter(|row| row.third_word == row.database_id)
        .count() as u32;
    let nations = rows
        .iter()
        .enumerate()
        .map(|(position, row)| Nation {
            nation_id: position as u32,
            database_id: row.database_id,
        })
        .collect();
    Ok(NationTable {
        nations,
        candidates: located.candidates,
        database_id_copies,
        section_ms,
        scan_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> &'static NationTableLayout {
        // Both editions register the same nation table, so either layout walks the same bytes.
        &fm27::NATION_TABLE
    }

    /// The byte length of a record whose every count is zero.
    fn plain_record_bytes() -> i64 {
        let mut bytes = 1;
        for step in layout().record_steps {
            bytes += if step.count_bytes == 0 {
                step.lead_bytes
            } else {
                // A zero count takes its own bytes and no entries.
                step.count_bytes
            };
        }
        bytes
    }

    /// A record of the layout's shape with every count zero, which is its shortest form.
    fn plain_record() -> Vec<u8> {
        let mut record = vec![0u8; plain_record_bytes() as usize];
        record[0] = layout().record_opening_byte as u8;
        record
    }

    /// A closing header: the row's position, its database id, and that id again.
    fn closing_header(position: u32, database_id: u32) -> Vec<u8> {
        let mut header = Vec::with_capacity(CLOSING_HEADER_BYTES as usize);
        header.extend_from_slice(&position.to_le_bytes());
        header.extend_from_slice(&database_id.to_le_bytes());
        header.extend_from_slice(&database_id.to_le_bytes());
        header
    }

    /// Distinct ids that cannot spell the row count's bytes, so the head stays the only
    /// place holding them together.
    fn ids(count: usize) -> Vec<u32> {
        (0..count).map(|at| 1000 + at as u32).collect()
    }

    /// A table head and one plain record per id, each closed by its own header.
    fn table_buffer(ids: &[u32]) -> Vec<u8> {
        let mut buf = (ids.len() as u32).to_le_bytes().to_vec();
        buf.push(0);
        for (position, &database_id) in ids.iter().enumerate() {
            buf.extend_from_slice(&plain_record());
            buf.extend_from_slice(&closing_header(position as u32, database_id));
        }
        buf
    }

    fn whole_table() -> Vec<u8> {
        table_buffer(&ids(layout().row_count as usize))
    }

    /// The one step carrying strings: a u16 entry count, then per entry one lead byte, four
    /// length-prefixed strings and twenty tail bytes.
    fn string_step() -> usize {
        layout()
            .record_steps
            .iter()
            .position(|step| step.strings > 0)
            .expect("the layout carries a string step")
    }

    #[test]
    fn the_table_is_located_by_its_row_count_and_walks_whole() {
        let buf = whole_table();
        let located = locate_table(&buf, layout());
        assert_eq!(located.tables.len(), 1);
        let rows = &located.tables[0];
        assert_eq!(rows.len(), layout().row_count as usize);
        assert_eq!(rows[0].database_id, 1000);
        assert_eq!(rows[0].third_word, 1000);
    }

    #[test]
    fn a_records_closing_header_is_its_own_ends() {
        let mut record = plain_record();
        record.extend_from_slice(&closing_header(0, 5));
        assert_eq!(
            closing_header_at(&record, 0, layout()),
            Some(plain_record_bytes())
        );
        // A record that does not open with the opening byte is not walked at all.
        let mut wrong_byte = plain_record();
        wrong_byte[0] = 1;
        assert_eq!(closing_header_at(&wrong_byte, 0, layout()), None);
    }

    #[test]
    fn a_string_step_advances_past_its_strings() {
        let step_at = string_step();
        let step = &layout().record_steps[step_at];
        assert_eq!((step.count_bytes, step.lead_bytes, step.strings), (2, 1, 4));
        // One entry of four one-byte strings, laid over a record whose counts are all zero.
        let mut record = vec![0u8; (plain_record_bytes() + 41) as usize];
        record[0] = layout().record_opening_byte as u8;
        let mut at = 1;
        let mut first_length_at = 0;
        for (index, step) in layout().record_steps.iter().enumerate() {
            if index == step_at {
                record[at..at + 2].copy_from_slice(&1u16.to_le_bytes());
                at += 2 + step.lead_bytes as usize;
                first_length_at = at;
                for _ in 0..step.strings {
                    record[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
                    at += 4 + 1;
                }
                at += step.tail_bytes as usize;
            } else if step.count_bytes == 0 {
                at += step.lead_bytes as usize;
            } else {
                at += step.count_bytes as usize;
            }
        }
        assert_eq!(at as i64, plain_record_bytes() + 41);
        record.extend_from_slice(&closing_header(0, 1000));
        assert_eq!(closing_header_at(&record, 0, layout()), Some(at as i64));
        // A string longer than the layout's ceiling is not a shape this table can hold.
        let length_at = first_length_at;
        record[length_at..length_at + 4]
            .copy_from_slice(&(layout().max_string_bytes as u32 + 1).to_le_bytes());
        assert_eq!(closing_header_at(&record, 0, layout()), None);
    }

    #[test]
    fn an_entry_count_over_the_ceiling_is_not_a_record() {
        // Step 1's count is a u16 right after step 0's four leading bytes.
        let count_at = 1 + 4;
        let mut record = plain_record();
        record[count_at..count_at + 2]
            .copy_from_slice(&(layout().max_entries as u16 + 1).to_le_bytes());
        assert_eq!(closing_header_at(&record, 0, layout()), None);
    }

    #[test]
    fn every_closing_header_holds_its_own_position() {
        let mut buf = whole_table();
        // Row 3's header claims to be row 4, so these records are not this table's.
        let header_at = (TABLE_HEAD_BYTES + 3 * (plain_record_bytes() + CLOSING_HEADER_BYTES))
            + plain_record_bytes();
        buf[header_at as usize..header_at as usize + 4].copy_from_slice(&4u32.to_le_bytes());
        assert!(locate_table(&buf, layout()).tables.is_empty());
    }

    #[test]
    fn database_ids_must_be_distinct_and_inside_the_range() {
        let mut repeated = whole_table();
        let header_at = (TABLE_HEAD_BYTES
            + 2 * (plain_record_bytes() + CLOSING_HEADER_BYTES)
            + plain_record_bytes()) as usize;
        // Row 2 stores row 0's id, which makes the second copy of it a repeated nation.
        repeated[header_at + 4..header_at + 8].copy_from_slice(&1000u32.to_le_bytes());
        assert!(locate_table(&repeated, layout()).tables.is_empty());
        // The range's lowest id is one, so a zero is outside it.
        let mut out_of_range = whole_table();
        out_of_range[header_at + 4..header_at + 8].copy_from_slice(&0u32.to_le_bytes());
        assert!(locate_table(&out_of_range, layout()).tables.is_empty());
    }

    #[test]
    fn a_table_of_another_row_count_is_not_this_table() {
        let buf = table_buffer(&ids(layout().row_count as usize - 1));
        let located = locate_table(&buf, layout());
        assert_eq!(located.candidates, 0);
        assert!(located.tables.is_empty());
    }

    #[test]
    fn two_walking_tables_are_ambiguous_and_neighbouring_starts_are_both_walked() {
        let one = whole_table();
        let mut buf = Vec::from([0u8]);
        buf.extend_from_slice(&one);
        buf.extend_from_slice(&one);
        let located = locate_table(&buf, layout());
        assert_eq!(located.candidates, 2);
        assert_eq!(located.tables.len(), 2);
    }

    #[test]
    fn a_row_exports_its_nation_and_database_ids() {
        let nation = Nation {
            nation_id: 250,
            database_id: 82_082_540,
        };
        assert_eq!(
            nation.json_line(),
            r#"{"nation_id":250,"database_id":82082540}"#
        );
    }
}
