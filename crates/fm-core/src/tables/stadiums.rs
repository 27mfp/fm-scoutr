//! The `stadiums` table: every ground the save's database holds, the club that owns it, and the
//! clubs that play their home matches there.
//!
//! Ported from `fmsave`'s `readers/stadiums.py`, quirks included. The table is a run of 181- or 184-byte
//! rows whose first field is the row's own ordinal, counting from one, and that ordinal is what
//! makes the table findable at all: nothing else in `game_db` says where it starts, the head sits
//! at no fixed fraction of the section, and the uid words are ordinary small integers. A pattern
//! of three ordinals one row apart is common enough to hit dozens of places in a section this
//! size, so a hit counts only when a dozen consecutive rows each store their own ordinal with the
//! uid written twice and a zero byte after it.
//!
//! The row with ordinal zero sits one unnamed row *before* that head, so the locator cannot vouch
//! for it. A word of zero is far too common to search on, so that row is taken only on its own
//! evidence: it reads as ordinal zero, carries no inline name, and holds a pitch length the pitch
//! check would accept, which a run of zero bytes does not. A uid the walk already read disqualifies
//! it, since those bytes are then not this table's first row.
//!
//! The walk steps row by row and stops at the first row that is not the next one. It never
//! resynchronises, deliberately: skipping bytes it could not read would turn a layout that had
//! moved into a shorter, quietly wrong table instead of a visibly empty one. Two row shapes exist,
//! told apart by one flag bit: a row carrying its name inline is longer by the name and the word
//! holding its length, so a name that cannot be read ends the walk rather than shifting it.
//!
//! The ordinal never leaves this module as a value: it is a position in a table, not an id the game
//! shows, so a save that added a row would renumber everything after it. What ships is the uid,
//! which is the stored value plus one, the same convention club uids follow. The one join that
//! does use the ordinal is a fixture's, because that is what a fixture stores.
//!
//! **No club record points at a ground.** Which clubs play their home matches at one is therefore
//! not a stored link: it comes from the fixture calendar, as the ground a club used for most of its
//! first-team home matches. Only the club's own first team votes, because a reserve or youth side
//! often plays elsewhere and pooling them can outvote the stadium the club calls home; a club with
//! fewer than the layout's minimum such matches gets no entry at all, so no ground is called a
//! club's home on the strength of one or two records, and two grounds used equally often leave the
//! lower uid so the answer never depends on calendar order. Owning a ground and playing at it are
//! different claims about the same row, so they stay in separate fields.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::ReadSession;
use crate::clubs;
use crate::container::{Container, Error, Result};
use crate::fixtures;
use crate::info::{Date, SaveInfo};
use crate::json::push_json_string;
use crate::layouts::{StadiumTableLayout, fm26, fm27};
use crate::scan::{MISSING_REFERENCE, for_each_match};

/// A ground can be older than any game date, so it keeps its own floor. A year below it reads as
/// no date, as does one past the latest year a game date decodes.
const EARLIEST_GROUND_YEAR: u16 = 1800;
/// The year ceiling the reference's game-date decoder uses, shared so a ground date past it is
/// treated as malformed rather than displayed.
const LATEST_GAME_YEAR: u16 = 2200;
/// The low bits of a stored date word hold the day of the year; the high bits hold a time slot.
const DAY_OF_YEAR_MASK: u16 = 0x1FF;
/// Day 1 of 1900 is what a row holds when it stores no date at all.
const NO_GROUND_DATE: (u16, u16) = (1, 1900);
/// `re.escape` matches the pattern's first four bytes, so only offsets holding that word can
/// start a locator hit; the byte is enough to find the candidates.
const FIRST_ORDINAL_BYTE: u8 = 1;
/// The team slot of a club's own first team, which is the only one that votes for its ground.
const FIRST_TEAM_SLOT: u32 = 0;
const BYTES_PER_WORD: i64 = 4;

fn byte_at(buf: &[u8], at: i64) -> Option<u8> {
    usize::try_from(at).ok().and_then(|at| buf.get(at).copied())
}

fn u16_at(buf: &[u8], at: i64) -> Option<u16> {
    let at = usize::try_from(at).ok()?;
    let bytes = buf.get(at..at + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().expect("2 bytes")))
}

fn u32_at(buf: &[u8], at: i64) -> Option<u32> {
    let at = usize::try_from(at).ok()?;
    let bytes = buf.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().expect("4 bytes")))
}

fn slice(buf: &[u8], from: i64, to: i64) -> Option<&[u8]> {
    let from = usize::try_from(from).ok()?;
    let to = usize::try_from(to).ok()?;
    buf.get(from..to)
}

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("game_db: {message}"))
}

/// The stadium layouts of a game edition, or None for an edition this reader does not carry.
pub fn stadium_layouts(major: u16) -> Option<&'static StadiumTableLayout> {
    match major {
        26 => Some(&fm26::STADIUM_TABLE),
        27 => Some(&fm27::STADIUM_TABLE),
        _ => None,
    }
}

/// The stadium layout of the save's game, or the error `fm` reports when it carries none.
pub fn stadium_layouts_for(info: &SaveInfo) -> Result<&'static StadiumTableLayout> {
    if info.measured_272_read_game_db() {
        return Ok(&fm27::STADIUM_TABLE_27_2);
    }
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(stadium_layouts)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no stadium layouts for",
                info.game
            ))
        })
}

/// One row of the stadium table, decoded but not yet joined to a club.
#[derive(Debug, PartialEq)]
struct GroundRow {
    /// The row's own place in the table, counting from one, or zero for the unnamed row before
    /// the located head. A fixture record stores this ordinal, not the ground's uid, so it is
    /// the only route from a match to its ground and it never leaves the crate.
    ordinal: u32,
    uid: u64,
    name: Option<String>,
    /// The ground's total capacity: seated and standing together.
    all_seater: u32,
    /// The seated part of the total, which is the same figure on an all-seater ground.
    u17: u32,
    expansion: u32,
    u25: u32,
    /// A public club index, or None when the row names no owner.
    owner_club_index: Option<u32>,
    b33: u8,
    capacity: u32,
    pitch_length: u16,
    pitch_width: u16,
    built: Option<Date>,
    rebuilt: Option<Date>,
    /// The third date's four bytes as one little-endian int: no screen has been found that
    /// names it, so it ships raw rather than decoded into a date it may not be.
    date_58: u32,
    pitch_min_length: u16,
    pitch_min_width: u16,
    pitch_max_length: u16,
    pitch_max_width: u16,
    flags: u8,
}

/// One ground of the save's database, with the owner joined to its club.
pub struct Stadium {
    pub uid: u64,
    pub name: Option<String>,
    pub total_capacity: u32,
    pub seated_capacity: u32,
    pub expansion_capacity: u32,
    /// Zero in the save means "not stored", which the reference exports as None.
    pub capacity: Option<u32>,
    pub owner_club_uid: Option<u32>,
    pub owner_club_name: Option<String>,
    /// The clubs that play their home matches here, by uid and by name, in uid order. Owning a
    /// ground and playing at it are different claims, so these are separate from the owner.
    pub home_club_uids: Vec<u32>,
    pub home_club_names: Vec<String>,
    pub pitch_length_dm: u16,
    pub pitch_width_dm: u16,
    pub pitch_min_length_dm: u16,
    pub pitch_min_width_dm: u16,
    pub pitch_max_length_dm: u16,
    pub pitch_max_width_dm: u16,
    pub built_date: Option<Date>,
    pub rebuilt_date: Option<Date>,
    pub u25: u32,
    pub b33: u8,
    pub date_58: u32,
    pub flags: u8,
}

impl Stadium {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Stadium`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(512);
        out.push_str("{\"uid\":");
        out.push_str(&self.uid.to_string());
        out.push_str(",\"name\":");
        match &self.name {
            Some(name) => push_json_string(&mut out, name),
            None => out.push_str("null"),
        }
        push_number(&mut out, "total_capacity", self.total_capacity as u64);
        push_number(&mut out, "seated_capacity", self.seated_capacity as u64);
        push_number(
            &mut out,
            "expansion_capacity",
            self.expansion_capacity as u64,
        );
        push_option_number(&mut out, "capacity", self.capacity.map(u64::from));
        push_option_number(
            &mut out,
            "owner_club_uid",
            self.owner_club_uid.map(u64::from),
        );
        out.push_str(",\"owner_club_name\":");
        match &self.owner_club_name {
            Some(name) => push_json_string(&mut out, name),
            None => out.push_str("null"),
        }
        push_numbers(&mut out, "home_club_uids", &self.home_club_uids);
        out.push_str(",\"home_club_names\":[");
        for (position, name) in self.home_club_names.iter().enumerate() {
            if position != 0 {
                out.push(',');
            }
            push_json_string(&mut out, name);
        }
        out.push(']');
        push_number(&mut out, "pitch_length_dm", self.pitch_length_dm as u64);
        push_number(&mut out, "pitch_width_dm", self.pitch_width_dm as u64);
        push_number(
            &mut out,
            "pitch_min_length_dm",
            self.pitch_min_length_dm as u64,
        );
        push_number(
            &mut out,
            "pitch_min_width_dm",
            self.pitch_min_width_dm as u64,
        );
        push_number(
            &mut out,
            "pitch_max_length_dm",
            self.pitch_max_length_dm as u64,
        );
        push_number(
            &mut out,
            "pitch_max_width_dm",
            self.pitch_max_width_dm as u64,
        );
        push_option_date(&mut out, "built_date", self.built_date);
        push_option_date(&mut out, "rebuilt_date", self.rebuilt_date);
        out.push_str(",\"unknown\":{\"u17\":");
        out.push_str(&self.seated_capacity.to_string());
        out.push_str(",\"u25\":");
        out.push_str(&self.u25.to_string());
        out.push_str(",\"b33\":");
        out.push_str(&self.b33.to_string());
        out.push_str(",\"date_58\":");
        out.push_str(&self.date_58.to_string());
        out.push_str(",\"flags_156\":");
        out.push_str(&self.flags.to_string());
        out.push_str("}}");
        out
    }
}

fn push_numbers(out: &mut String, name: &str, values: &[u32]) {
    out.push_str(",\"");
    out.push_str(name);
    out.push_str("\":[");
    for (position, value) in values.iter().enumerate() {
        if position != 0 {
            out.push(',');
        }
        out.push_str(&value.to_string());
    }
    out.push(']');
}

fn push_number(out: &mut String, name: &str, value: u64) {
    out.push_str(",\"");
    out.push_str(name);
    out.push_str("\":");
    out.push_str(&value.to_string());
}

fn push_option_number(out: &mut String, name: &str, value: Option<u64>) {
    out.push_str(",\"");
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(value) => out.push_str(&value.to_string()),
        None => out.push_str("null"),
    }
}

fn push_option_date(out: &mut String, name: &str, value: Option<Date>) {
    out.push_str(",\"");
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(date) => push_json_string(out, &date.to_string()),
        None => out.push_str("null"),
    }
}

/// A built or rebuilt date, or None for the no-date value and for malformed values.
///
/// Unlike a game date, a ground's date may fall before 1901: a ground built in the 1800s stores
/// that year, and the game's own facilities screen shows it as stored.
fn ground_date(buf: &[u8], at: i64) -> Option<Date> {
    let packed = u16_at(buf, at)?;
    let year = u16_at(buf, at + 2)?;
    let day_of_year = packed & DAY_OF_YEAR_MASK;
    if (day_of_year, year) == NO_GROUND_DATE {
        return None;
    }
    if !(EARLIEST_GROUND_YEAR..=LATEST_GAME_YEAR).contains(&year) {
        return None;
    }
    let days_in_year = if is_leap_year(year) { 366 } else { 365 };
    if day_of_year == 0 || day_of_year > days_in_year {
        return None;
    }
    Some(date_from_day_of_year(year, day_of_year))
}

fn is_leap_year(year: u16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// The calendar date a stored day of the year stands for; `day_of_year` must already be within
/// the year's length.
fn date_from_day_of_year(year: u16, day_of_year: u16) -> Date {
    const MONTH_DAYS: [u16; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut remaining = day_of_year;
    for (index, days) in MONTH_DAYS.iter().enumerate() {
        let days = if index == 1 && is_leap_year(year) {
            29
        } else {
            *days
        };
        if remaining <= days {
            return Date {
                year,
                month: index as u8 + 1,
                day: remaining as u8,
            };
        }
        remaining -= days;
    }
    Date {
        year,
        month: 12,
        day: 31,
    }
}

/// The bytes the row's header spans, derived from the layout so a moved field cannot read past it.
fn header_extent(layout: &StadiumTableLayout) -> i64 {
    [
        layout.ordinal_offset + BYTES_PER_WORD,
        layout.uid_offset + BYTES_PER_WORD,
        layout.uid_copy_offset + BYTES_PER_WORD,
        layout.zero_byte_offset + 1,
    ]
    .into_iter()
    .max()
    .unwrap_or(0)
}

/// Whether a row with ordinal `expected` starts at `row_offset`: the uid doubled, then a zero byte.
fn row_heads_at(
    game_db: &[u8],
    row_offset: i64,
    layout: &StadiumTableLayout,
    expected: u32,
) -> bool {
    if row_offset < 0 || row_offset + layout.row_bytes > game_db.len() as i64 {
        return false;
    }
    let (Some(ordinal), Some(uid), Some(uid_copy), Some(zero)) = (
        u32_at(game_db, row_offset + layout.ordinal_offset),
        u32_at(game_db, row_offset + layout.uid_offset),
        u32_at(game_db, row_offset + layout.uid_copy_offset),
        byte_at(game_db, row_offset + layout.zero_byte_offset),
    ) else {
        return false;
    };
    ordinal == expected && uid == uid_copy && zero == 0
}

/// Whether `locator_rows` rows from `head_offset` read ordinals 1, 2, 3 ... one stride apart.
fn table_starts_here(game_db: &[u8], head_offset: i64, layout: &StadiumTableLayout) -> bool {
    (0..layout.locator_rows).all(|step| {
        row_heads_at(
            game_db,
            head_offset + step * layout.row_bytes,
            layout,
            (step + 1) as u32,
        )
    })
}

/// Where the table starts, and how many places the locator pattern matched on the way there.
struct LocatedHead {
    head_offset: Option<i64>,
    locator_hits: u64,
}

/// The first accepted table head, and how often the pattern matched.
///
/// The search resumes one byte past each match rather than past its end, since the pattern spans
/// three rows and a real head can sit inside another match's reach. Every match counts even after
/// the head is found, because the count is how selective the acceptance test had to be.
fn locate_table(game_db: &[u8], layout: &StadiumTableLayout) -> LocatedHead {
    let span = 2 * layout.row_bytes + BYTES_PER_WORD;
    let buffer_length = game_db.len() as i64;
    let mut head_offset = None;
    let mut locator_hits = 0;
    for_each_match(
        game_db,
        &[FIRST_ORDINAL_BYTE],
        0,
        game_db.len(),
        &mut |at| {
            let at = at as i64;
            if at + span > buffer_length {
                return true;
            }
            if u32_at(game_db, at) != Some(1)
                || u32_at(game_db, at + layout.row_bytes) != Some(2)
                || u32_at(game_db, at + 2 * layout.row_bytes) != Some(3)
            {
                return true;
            }
            locator_hits += 1;
            if head_offset.is_none() && table_starts_here(game_db, at, layout) {
                head_offset = Some(at);
            }
            true
        },
    );
    LocatedHead {
        head_offset,
        locator_hits,
    }
}

/// One row's fields, with the uid raised into the public space and the dates decoded.
fn decode_row(
    game_db: &[u8],
    row_offset: i64,
    ordinal: u32,
    name: Option<String>,
    layout: &StadiumTableLayout,
) -> Result<GroundRow> {
    let truncated = || layout_mismatch("a stadium row is truncated");
    let stored_uid = u32_at(game_db, row_offset + layout.uid_offset).ok_or_else(truncated)?;
    let stored_owner = u32_at(game_db, row_offset + layout.owner_offset).ok_or_else(truncated)?;
    Ok(GroundRow {
        ordinal,
        // The stored value plus one, the same convention club uids follow. A stored
        // missing-reference word therefore lands above the u32 space and stays distinct.
        uid: u64::from(stored_uid) + 1,
        name,
        all_seater: u32_at(game_db, row_offset + layout.all_seater_offset).ok_or_else(truncated)?,
        u17: u32_at(game_db, row_offset + layout.u17_offset).ok_or_else(truncated)?,
        expansion: u32_at(game_db, row_offset + layout.expansion_offset).ok_or_else(truncated)?,
        u25: u32_at(game_db, row_offset + layout.u25_offset).ok_or_else(truncated)?,
        owner_club_index: (stored_owner != MISSING_REFERENCE).then_some(stored_owner),
        b33: byte_at(game_db, row_offset + layout.b33_offset).ok_or_else(truncated)?,
        capacity: u32_at(game_db, row_offset + layout.capacity_offset).ok_or_else(truncated)?,
        pitch_length: u16_at(game_db, row_offset + layout.pitch_length_offset)
            .ok_or_else(truncated)?,
        pitch_width: u16_at(game_db, row_offset + layout.pitch_width_offset)
            .ok_or_else(truncated)?,
        built: ground_date(game_db, row_offset + layout.built_offset),
        rebuilt: ground_date(game_db, row_offset + layout.rebuilt_offset),
        date_58: u32_at(game_db, row_offset + layout.date_58_offset).ok_or_else(truncated)?,
        pitch_min_length: u16_at(game_db, row_offset + layout.pitch_min_length_offset)
            .ok_or_else(truncated)?,
        pitch_min_width: u16_at(game_db, row_offset + layout.pitch_min_width_offset)
            .ok_or_else(truncated)?,
        pitch_max_length: u16_at(game_db, row_offset + layout.pitch_max_length_offset)
            .ok_or_else(truncated)?,
        pitch_max_width: u16_at(game_db, row_offset + layout.pitch_max_width_offset)
            .ok_or_else(truncated)?,
        flags: byte_at(game_db, row_offset + layout.flags_offset).ok_or_else(truncated)?,
    })
}

/// (name, row length) for a row carrying one, or None when the name cannot be read.
///
/// A length outside the layout's range, a name running past the section, and text that is not
/// valid UTF-8 all read as None, which ends the walk: the next row's position depends on this
/// length, so a length that cannot be trusted makes every row after it unreadable too.
fn inline_name(
    game_db: &[u8],
    row_offset: i64,
    layout: &StadiumTableLayout,
) -> Option<(String, i64)> {
    let name_length = u32_at(game_db, row_offset + layout.name_length_offset)? as i64;
    let (lowest_length, highest_length) = layout.name_length_range;
    if !(lowest_length..=highest_length).contains(&name_length) {
        return None;
    }
    let text_start = row_offset + layout.name_offset;
    let row_length = layout.row_bytes + layout.named_row_extra_bytes + name_length;
    if row_offset + row_length > game_db.len() as i64 {
        return None;
    }
    let text = std::str::from_utf8(slice(game_db, text_start, text_start + name_length)?).ok()?;
    Some((text.to_owned(), row_length))
}

/// Recognise the closing header before decoding it as a ground.
///
/// The header repeats the next ordinal and allocation uid, followed by a fixed marker and a third
/// copy of that uid. Bytes after it belong to another table, so neither a row-sized read nor a
/// single word from the following data can establish the boundary.
fn reached_table_end(
    game_db: &[u8],
    stop_offset: i64,
    layout: &StadiumTableLayout,
    expected_ordinal: u32,
) -> bool {
    let end = header_extent(layout)
        .max(layout.closing_uid_offset + BYTES_PER_WORD)
        .max(layout.closing_marker_offset + layout.closing_marker.len() as i64);
    if stop_offset < 0 || stop_offset + end > game_db.len() as i64 {
        return false;
    }
    let (Some(ordinal), Some(uid), Some(uid_copy), Some(closing_uid)) = (
        u32_at(game_db, stop_offset + layout.ordinal_offset),
        u32_at(game_db, stop_offset + layout.uid_offset),
        u32_at(game_db, stop_offset + layout.uid_copy_offset),
        u32_at(game_db, stop_offset + layout.closing_uid_offset),
    ) else {
        return false;
    };
    let marker_start = stop_offset + layout.closing_marker_offset;
    let marker = slice(
        game_db,
        marker_start,
        marker_start + layout.closing_marker.len() as i64,
    );
    ordinal == expected_ordinal
        && uid_copy == uid
        && marker == Some(layout.closing_marker)
        && closing_uid == uid
}

/// The rows one walk read, and the offset it stopped at.
struct WalkedRows {
    rows: Vec<GroundRow>,
    stop_offset: i64,
}

/// Step through the table from its first row, stopping at the first row that is not next.
fn walk_rows(game_db: &[u8], head_offset: i64, layout: &StadiumTableLayout) -> Result<WalkedRows> {
    let mut rows: Vec<GroundRow> = Vec::new();
    let mut row_offset = head_offset;
    let mut ordinal: u32 = 1;
    while !reached_table_end(game_db, row_offset, layout, ordinal) {
        if !row_heads_at(game_db, row_offset, layout, ordinal) {
            break;
        }
        let mut name: Option<String> = None;
        let mut row_length = layout.row_bytes;
        if byte_at(game_db, row_offset + layout.flags_offset)
            .is_some_and(|flags| flags & layout.inline_name_flag as u8 != 0)
        {
            let Some((read_name, read_length)) = inline_name(game_db, row_offset, layout) else {
                break;
            };
            name = Some(read_name);
            row_length = read_length;
        }
        rows.push(decode_row(game_db, row_offset, ordinal, name, layout)?);
        row_offset += row_length;
        ordinal += 1;
    }
    Ok(WalkedRows {
        rows,
        stop_offset: row_offset,
    })
}

/// The row with ordinal zero, one unnamed row before the head, or None when none reads.
///
/// The locator vouches for the rows from ordinal one on, but not for this one, so the row has to
/// stand on its own: the head of a row with ordinal zero, no inline name (a named row there would
/// end past the head rather than at it), and a pitch length inside the range the pitch check
/// judges, which a run of zero bytes does not hold. The ground's own pitch limits are not
/// required, because a few real grounds store a pitch past their own maximum.
fn ordinal_zero_row(
    game_db: &[u8],
    head_offset: i64,
    layout: &StadiumTableLayout,
) -> Result<Option<GroundRow>> {
    let row_offset = head_offset - layout.row_bytes;
    if !row_heads_at(game_db, row_offset, layout, 0) {
        return Ok(None);
    }
    if byte_at(game_db, row_offset + layout.flags_offset)
        .is_some_and(|flags| flags & layout.inline_name_flag as u8 != 0)
    {
        return Ok(None);
    }
    let row = decode_row(game_db, row_offset, 0, None, layout)?;
    let (lowest_length, highest_length) = layout.pitch_length_range;
    if !(lowest_length..=highest_length).contains(&i64::from(row.pitch_length)) {
        return Ok(None);
    }
    Ok(Some(row))
}

/// Every ground the walk read, with what locating and walking it cost.
pub(crate) struct GroundIndex {
    rows: Vec<GroundRow>,
    locator_hits: u64,
    reached_table_end: bool,
    pub(crate) locate_ms: f64,
    pub(crate) walk_ms: f64,
}

impl GroundIndex {
    /// The stadium uid for each table ordinal, which is what a fixture's stored ground
    /// resolves through. Ordinals run from zero, or from one when the row before the located
    /// head was not accepted, and uids are unique by the walk's own check.
    pub(crate) fn uid_by_ordinal(&self) -> HashMap<u32, u64> {
        self.rows.iter().map(|row| (row.ordinal, row.uid)).collect()
    }

    /// The grounds that store their name, by the same ordinal, so a fixture can carry the name
    /// of the ground it joins to without the name being a second join of its own.
    pub(crate) fn name_by_ordinal(&self) -> HashMap<u32, String> {
        self.rows
            .iter()
            .filter_map(|row| row.name.clone().map(|name| (row.ordinal, name)))
            .collect()
    }
}

/// Walk the stadium table and return its grounds in table order.
pub(crate) fn read_index(game_db: &[u8], layout: &StadiumTableLayout) -> Result<GroundIndex> {
    let started = Instant::now();
    let located = locate_table(game_db, layout);
    let locate_ms = started.elapsed().as_secs_f64() * 1000.0;
    let Some(head_offset) = located.head_offset else {
        return Err(layout_mismatch("no stadium table found"));
    };
    let started = Instant::now();
    let walked = walk_rows(game_db, head_offset, layout)?;
    // A repeated uid would merge two grounds' clubs into one row and let whichever row came last
    // claim the other's owner, so it is an error rather than a count.
    let mut seen: HashSet<u64> = HashSet::with_capacity(walked.rows.len());
    for row in &walked.rows {
        if !seen.insert(row.uid) {
            return Err(layout_mismatch("a stadium uid appears in two rows"));
        }
    }
    let mut rows = walked.rows;
    let walked_count = rows.len();
    // A uid the walk already read means the bytes before the head are not this table's first row,
    // so they are left out rather than raised on: the walked table is still sound.
    if let Some(first_row) = ordinal_zero_row(game_db, head_offset, layout)?
        && !seen.contains(&first_row.uid)
    {
        rows.insert(0, first_row);
    }
    let reached_table_end = reached_table_end(
        game_db,
        walked.stop_offset,
        layout,
        (walked_count as u32).wrapping_add(1),
    );
    let walk_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(GroundIndex {
        rows,
        locator_hits: located.locator_hits,
        reached_table_end,
        locate_ms,
        walk_ms,
    })
}

/// The stadiums table of one save: every ground, the club that owns it, and the clubs that play
/// their home matches there.
pub struct StadiumTable {
    pub stadiums: Vec<Stadium>,
    pub locator_hits: u64,
    pub reached_table_end: bool,
    pub section_ms: f64,
    pub locate_ms: f64,
    pub walk_ms: f64,
    pub clubs_ms: f64,
    pub join_ms: f64,
    pub calendar_ms: f64,
    /// The clubs the calendar gave a home ground, and how many grounds that named.
    pub clubs_with_home_ground: usize,
    pub grounds_with_home_clubs: usize,
}

impl StadiumTable {
    /// Every ground's JSON line, in table order.
    pub fn json_lines(&self) -> Vec<String> {
        self.stadiums.iter().map(Stadium::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        let named = self
            .stadiums
            .iter()
            .filter(|row| row.name.is_some())
            .count();
        let owned = self
            .stadiums
            .iter()
            .filter(|row| row.owner_club_uid.is_some())
            .count();
        let home_clubs: usize = self
            .stadiums
            .iter()
            .map(|row| row.home_club_uids.len())
            .sum();
        format!(
            "{} stadiums ({named} named, {owned} with an owner, {home_clubs} home-club link(s)) in \
             {:.1} ms: locate {:.1} ms, walk {:.1} ms, club index {:.1} ms, owners {:.1} ms, \
             calendar {:.1} ms (game_db section {:.1} ms); {} locator hit(s), table end {}, {} \
             club(s) for {} ground(s) with a home club",
            self.stadiums.len(),
            self.locate_ms + self.walk_ms + self.clubs_ms + self.join_ms + self.calendar_ms,
            self.locate_ms,
            self.walk_ms,
            self.clubs_ms,
            self.join_ms,
            self.calendar_ms,
            self.section_ms,
            self.locator_hits,
            if self.reached_table_end {
                "reached"
            } else {
                "not reached"
            },
            self.clubs_with_home_ground,
            self.grounds_with_home_clubs,
        )
    }
}

/// The ground each club plays most of its first-team home matches at, as club uid -> stadium uid.
///
/// Only a club's own first team counts: a reserve or youth side often plays elsewhere, and
/// counting its matches would move the vote to a ground the club does not call home. A club with
/// fewer than `minimum_fixtures` such matches in the calendar gets no entry at all, so no ground is
/// called a club's home on the strength of one or two records. Two grounds used equally often leave
/// the lower uid, so the answer never depends on calendar order.
fn home_grounds(fixtures: &[fixtures::Fixture], minimum_fixtures: i64) -> HashMap<u32, u64> {
    let mut votes: HashMap<u32, HashMap<u64, i64>> = HashMap::new();
    for fixture in fixtures {
        let (Some(club_uid), Some(stadium_uid)) = (fixture.home_club_uid, fixture.stadium_uid)
        else {
            continue;
        };
        if fixture.home_team_slot != Some(FIRST_TEAM_SLOT) {
            continue;
        }
        *votes
            .entry(club_uid)
            .or_default()
            .entry(stadium_uid)
            .or_insert(0) += 1;
    }
    votes
        .into_iter()
        .filter(|(_, counts)| counts.values().sum::<i64>() >= minimum_fixtures)
        .map(|(club_uid, counts)| {
            let stadium_uid = counts
                .iter()
                .max_by_key(|(stadium_uid, count)| (**count, std::cmp::Reverse(**stadium_uid)))
                .map(|(stadium_uid, _)| *stadium_uid);
            (club_uid, stadium_uid)
        })
        .filter_map(|(club_uid, stadium_uid)| stadium_uid.map(|uid| (club_uid, uid)))
        .collect()
}

/// Read the stadiums table of one save.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<StadiumTable> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<StadiumTable> {
    let layout = stadium_layouts_for(session.info)?;
    let index = session.grounds()?;
    let club_read = session.clubs()?;
    let section_ms = session.game_db()?.elapsed_ms;
    let clubs_ms = club_read.total_ms;
    let started = Instant::now();
    let calendar = session.calendar()?;
    let home_ground = home_grounds(
        &calendar.table.fixtures,
        layout.home_ground_minimum_fixtures,
    );
    // The uids and the names of a ground's home clubs come off the same club records, so the two
    // lists a row carries are the same length and in the same order by construction.
    let mut home_clubs_by_stadium_uid: HashMap<u64, Vec<&clubs::Club>> = HashMap::new();
    for (club_uid, stadium_uid) in &home_ground {
        if let Some(club) = club_read.index.club(*club_uid) {
            home_clubs_by_stadium_uid
                .entry(*stadium_uid)
                .or_default()
                .push(club);
        }
    }
    for home_clubs in home_clubs_by_stadium_uid.values_mut() {
        home_clubs.sort_by_key(|club| club.uid);
    }
    let calendar_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let stadiums: Vec<Stadium> = index
        .rows
        .iter()
        .map(|row| {
            let owner_club_uid = row
                .owner_club_index
                .and_then(|club_index| club_read.index.club_uid_by_index(club_index));
            let home_clubs = home_clubs_by_stadium_uid
                .get(&row.uid)
                .map(Vec::as_slice)
                .unwrap_or_default();
            Stadium {
                uid: row.uid,
                name: row.name.clone(),
                total_capacity: row.all_seater,
                seated_capacity: row.u17,
                expansion_capacity: row.expansion,
                capacity: (row.capacity != 0).then_some(row.capacity),
                owner_club_uid,
                owner_club_name: owner_club_uid
                    .and_then(|uid| club_read.index.club(uid).map(|club| club.name.clone())),
                home_club_uids: home_clubs.iter().map(|club| club.uid).collect(),
                home_club_names: home_clubs.iter().map(|club| club.name.clone()).collect(),
                pitch_length_dm: row.pitch_length,
                pitch_width_dm: row.pitch_width,
                pitch_min_length_dm: row.pitch_min_length,
                pitch_min_width_dm: row.pitch_min_width,
                pitch_max_length_dm: row.pitch_max_length,
                pitch_max_width_dm: row.pitch_max_width,
                built_date: row.built,
                rebuilt_date: row.rebuilt,
                u25: row.u25,
                b33: row.b33,
                date_58: row.date_58,
                flags: row.flags,
            }
        })
        .collect();
    let join_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(StadiumTable {
        stadiums,
        locator_hits: index.locator_hits,
        reached_table_end: index.reached_table_end,
        section_ms,
        locate_ms: index.locate_ms,
        walk_ms: index.walk_ms,
        clubs_ms,
        join_ms,
        calendar_ms,
        clubs_with_home_ground: home_ground.len(),
        grounds_with_home_clubs: home_clubs_by_stadium_uid.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> &'static StadiumTableLayout {
        &fm27::STADIUM_TABLE
    }

    fn row_bytes() -> i64 {
        layout().row_bytes
    }

    /// Write a row header and a pitch length the pitch check accepts.
    fn write_row(buf: &mut [u8], at: i64, ordinal: u32, uid: u32, pitch_length: u16) {
        let at = at as usize;
        buf[at..at + 4].copy_from_slice(&ordinal.to_le_bytes());
        buf[at + 4..at + 8].copy_from_slice(&uid.to_le_bytes());
        buf[at + 8..at + 12].copy_from_slice(&uid.to_le_bytes());
        buf[at + 12] = 0;
        let pitch_at = at + layout().pitch_length_offset as usize;
        buf[pitch_at..pitch_at + 2].copy_from_slice(&pitch_length.to_le_bytes());
    }

    /// A row whose flags byte says it carries no inline name.
    fn write_plain_row(buf: &mut [u8], at: i64, ordinal: u32, uid: u32) {
        write_row(buf, at, ordinal, uid, 1005);
    }

    /// A closing header: the next ordinal and uid, the marker, then the uid again.
    fn write_closing_header(buf: &mut [u8], at: i64, ordinal: u32, uid: u32) {
        let at = at as usize;
        buf[at..at + 4].copy_from_slice(&ordinal.to_le_bytes());
        buf[at + 4..at + 8].copy_from_slice(&uid.to_le_bytes());
        buf[at + 8..at + 12].copy_from_slice(&uid.to_le_bytes());
        let marker_at = at + layout().closing_marker_offset as usize;
        buf[marker_at..marker_at + layout().closing_marker.len()]
            .copy_from_slice(layout().closing_marker);
        let closing_uid_at = at + layout().closing_uid_offset as usize;
        buf[closing_uid_at..closing_uid_at + 4].copy_from_slice(&uid.to_le_bytes());
    }

    /// A table with an ordinal-zero row, `rows` numbered rows and a closing header.
    fn table_buffer(rows: u32) -> Vec<u8> {
        let total = (rows as i64 + 2) * row_bytes();
        let mut buf = vec![0u8; total as usize];
        write_plain_row(&mut buf, 0, 0, 500);
        for ordinal in 1..=rows {
            write_plain_row(
                &mut buf,
                row_bytes() * ordinal as i64,
                ordinal,
                600 + ordinal,
            );
        }
        write_closing_header(
            &mut buf,
            row_bytes() * (rows as i64 + 1),
            rows + 1,
            600 + rows + 1,
        );
        buf
    }

    #[test]
    fn the_locator_needs_a_dozen_numbered_rows() {
        let buf = table_buffer(12);
        let located = locate_table(&buf, layout());
        assert_eq!(located.head_offset, Some(row_bytes()));
        assert_eq!(located.locator_hits, 1);
        // Rows 1..11 with no twelfth row cannot satisfy the dozen-row acceptance test.
        let short = table_buffer(12);
        let short = &short[..(row_bytes() * 12) as usize];
        assert_eq!(locate_table(short, layout()).head_offset, None);
    }

    #[test]
    fn the_walk_stops_at_the_closing_header() {
        let buf = table_buffer(12);
        let walked = walk_rows(&buf, row_bytes(), layout()).expect("the walk fits");
        assert_eq!(walked.rows.len(), 12);
        // The uid is the stored value plus one, which is why 601 is stored as 602.
        assert_eq!(walked.rows[0].uid, 602);
        assert_eq!(walked.rows[11].uid, 613);
        // The ordinal is a position in the table, never an id: only the uid is raised by one.
        assert_eq!(walked.rows[0].pitch_length, 1005);
        assert!(walked.rows[0].name.is_none());
    }

    #[test]
    fn the_walk_stops_at_a_row_that_is_not_next() {
        let mut buf = table_buffer(12);
        // Row 5 stores the wrong ordinal, so rows after it are not this table's.
        write_plain_row(&mut buf, row_bytes() * 5, 6, 999);
        let walked = walk_rows(&buf, row_bytes(), layout()).expect("the walk fits");
        assert_eq!(walked.rows.len(), 4);
        assert_eq!(walked.stop_offset, row_bytes() * 5);
    }

    #[test]
    fn a_named_row_is_longer_by_its_name_and_length() {
        let mut buf = vec![0u8; (row_bytes() * 3 + 64) as usize];
        write_plain_row(&mut buf, 0, 1, 700);
        let flags_at = layout().flags_offset as usize;
        buf[flags_at] = layout().inline_name_flag as u8;
        let name = "The Old Ground";
        let length_at = layout().name_length_offset as usize;
        buf[length_at..length_at + 4].copy_from_slice(&(name.len() as u32).to_le_bytes());
        let text_at = layout().name_offset as usize;
        buf[text_at..text_at + name.len()].copy_from_slice(name.as_bytes());
        assert_eq!(
            inline_name(&buf, 0, layout()),
            Some((name.to_owned(), row_bytes() + 4 + name.len() as i64))
        );
        // A length outside the layout's range ends the walk rather than shifting it.
        buf[length_at..length_at + 4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(inline_name(&buf, 0, layout()), None);
    }

    #[test]
    fn the_closing_header_is_not_a_ground() {
        let buf = table_buffer(12);
        let closing_at = row_bytes() * 13;
        assert!(reached_table_end(&buf, closing_at, layout(), 13));
        // The same bytes with the wrong expected ordinal are a row, not the end.
        assert!(!reached_table_end(&buf, closing_at, layout(), 12));
        // So are they with the marker damaged.
        let mut damaged = buf.clone();
        damaged[closing_at as usize + layout().closing_marker_offset as usize] = 1;
        assert!(!reached_table_end(&damaged, closing_at, layout(), 13));
    }

    #[test]
    fn the_ordinal_zero_row_is_taken_only_on_its_own_evidence() {
        let buf = table_buffer(12);
        let row = ordinal_zero_row(&buf, row_bytes(), layout())
            .expect("the row fits")
            .expect("the row is a ground");
        assert_eq!(row.uid, 501);
        // A pitch length outside the pitch check's range disqualifies it.
        let mut bad_pitch = buf.clone();
        let pitch_at = layout().pitch_length_offset as usize;
        bad_pitch[pitch_at..pitch_at + 2].copy_from_slice(&800u16.to_le_bytes());
        assert_eq!(
            ordinal_zero_row(&bad_pitch, row_bytes(), layout()).expect("the row fits"),
            None
        );
        // So does an inline name: such a row would end past the head, not at it.
        let mut named = buf.clone();
        named[layout().flags_offset as usize] = layout().inline_name_flag as u8;
        assert_eq!(
            ordinal_zero_row(&named, row_bytes(), layout()).expect("the row fits"),
            None
        );
    }

    #[test]
    fn ground_dates_keep_their_own_floor() {
        let date = |day: u16, year: u16| {
            let mut buf = vec![0u8; 4];
            buf[..2].copy_from_slice(&day.to_le_bytes());
            buf[2..].copy_from_slice(&year.to_le_bytes());
            ground_date(&buf, 0)
        };
        // Day 1 of 1900 is the value a row holds when it has no date.
        assert_eq!(date(1, 1900), None);
        // A ground built in the 1800s keeps its year, unlike a game date.
        assert_eq!(
            date(1, 1899),
            Some(Date {
                year: 1899,
                month: 1,
                day: 1
            })
        );
        assert_eq!(date(1, 1799), None);
        assert_eq!(date(1, 2201), None);
        // Day 60 of a leap year is 29 February, and of a common year 1 March.
        assert_eq!(
            date(60, 2000),
            Some(Date {
                year: 2000,
                month: 2,
                day: 29
            })
        );
        assert_eq!(
            date(60, 1900),
            Some(Date {
                year: 1900,
                month: 3,
                day: 1
            })
        );
        // Day 366 exists only in a leap year, and day 0 never does.
        assert_eq!(date(366, 2000).map(|date| date.day), Some(31));
        assert_eq!(date(366, 2001), None);
        assert_eq!(date(0, 2001), None);
    }

    #[test]
    fn home_grounds_vote_only_for_a_clubs_first_team() {
        let at = |club: u32, stadium: u64, slot: u32| {
            fixtures::Fixture::for_home_ground(Some(club), Some(stadium), slot)
        };
        let mut calendar = Vec::new();
        // The first team's ground wins over a reserve side's, however often the reserves play.
        calendar.extend((0..4).map(|_| at(1, 10, 0)));
        calendar.extend((0..5).map(|_| at(1, 11, 1)));
        // A club with fewer than the minimum matches has no home ground at all.
        calendar.extend((0..3).map(|_| at(2, 12, 0)));
        let grounds = home_grounds(&calendar, 4);
        assert_eq!(grounds.get(&1), Some(&10));
        assert_eq!(grounds.get(&2), None);
        // Two grounds used equally often leave the lower uid, so record order never decides.
        let tie: Vec<_> = [at(3, 21, 0), at(3, 20, 0), at(3, 21, 0), at(3, 20, 0)]
            .into_iter()
            .collect();
        assert_eq!(home_grounds(&tie, 4).get(&3), Some(&20));
        // A match whose club or ground does not resolve contributes no vote.
        let unresolved = [
            fixtures::Fixture::for_home_ground(None, Some(30), 0),
            fixtures::Fixture::for_home_ground(Some(4), None, 0),
        ];
        assert!(home_grounds(&unresolved, 1).is_empty());
    }

    #[test]
    fn a_stadium_json_line_matches_the_reference_shape() {
        let stadium = Stadium {
            uid: 601,
            name: None,
            total_capacity: 6085,
            seated_capacity: 1323,
            expansion_capacity: 7000,
            capacity: Some(5450),
            owner_club_uid: Some(601),
            owner_club_name: Some("Altrincham".into()),
            home_club_uids: vec![601],
            home_club_names: vec!["Altrincham".into()],
            pitch_length_dm: 1005,
            pitch_width_dm: 694,
            pitch_min_length_dm: 900,
            pitch_min_width_dm: 550,
            pitch_max_length_dm: 1200,
            pitch_max_width_dm: 900,
            built_date: Some(Date {
                year: 1910,
                month: 1,
                day: 1,
            }),
            rebuilt_date: None,
            u25: 0,
            b33: 15,
            date_58: 124518401,
            flags: 0,
        };
        assert_eq!(
            stadium.json_line(),
            "{\"uid\":601,\"name\":null,\"total_capacity\":6085,\"seated_capacity\":1323,\
             \"expansion_capacity\":7000,\"capacity\":5450,\"owner_club_uid\":601,\
             \"owner_club_name\":\"Altrincham\",\"home_club_uids\":[601],\
             \"home_club_names\":[\"Altrincham\"],\"pitch_length_dm\":1005,\"pitch_width_dm\":694,\
             \"pitch_min_length_dm\":900,\"pitch_min_width_dm\":550,\"pitch_max_length_dm\":1200,\
             \"pitch_max_width_dm\":900,\"built_date\":\"1910-01-01\",\"rebuilt_date\":null,\
             \"unknown\":{\"u17\":1323,\"u25\":0,\"b33\":15,\"date_58\":124518401,\
             \"flags_156\":0}}"
        );
    }
    #[test]
    fn the_2721_grounds_reach_the_closing_marker_after_an_inline_name() {
        let layout_2721 = stadium_layouts_for(&crate::info::fixture_2721()).unwrap();
        let name = "Estádio";
        let end = 14 * 184 + 4 + name.len();
        let mut buf = vec![0u8; end + 184];
        for i in 0..=13 {
            write_plain_row(&mut buf, 184 * i64::from(i), i, 600 + i);
        }
        let row = &mut buf[13 * 184..end];
        for (off, value) in [(70, 900u16), (72, 550), (74, 1100), (76, 700)] {
            row[off..off + 2].copy_from_slice(&value.to_le_bytes());
        }
        row[159] = 16;
        row[161..165].copy_from_slice(&(name.len() as u32).to_le_bytes());
        row[165..165 + name.len()].copy_from_slice(name.as_bytes());
        write_closing_header(&mut buf, end as i64, 14, 614);
        assert!(read_index(&buf, layout()).is_err());
        let grounds = read_index(&buf, layout_2721).unwrap();
        assert!(grounds.reached_table_end);
        assert_eq!(grounds.rows.len(), 14);
        assert_eq!(grounds.rows[13].name.as_deref(), Some(name));
        assert_eq!(grounds.rows[13].pitch_min_length, 900);
        assert_eq!(grounds.rows[13].pitch_max_width, 700);
    }
}
