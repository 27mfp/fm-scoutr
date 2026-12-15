//! The `sponsorships` table: every sponsorship contract a club's own record lists.
//!
//! Ported from `fmsave`'s `readers/finances.py`, quirks included. The contracts sit **after** the
//! club's monthly finance chain, behind a counted prefix that is what makes them that club's
//! primary sponsor list rather than some later run of sponsor-shaped bytes. So this reader
//! locates the chain first (`finances.rs`), reads the prefix from where the chain ends, and only
//! then reads the rows the prefix's own count names.
//!
//! The prefix is a null-date marker, two dates and a counted collection of fixed entries, and a
//! fixed suffix follows that collection. The suffix's reserved bytes and dates are what place the
//! primary count inside it, so a prefix that fails any of those checks yields **no list at all**:
//! later sponsor-shaped data is never a fallback, because a list read from the wrong place would
//! look exactly as convincing as a real one.
//!
//! **An explicit zero count is a decoded empty list**, not a missing one, and a list whose rows
//! fail their checks is dropped whole rather than shortened: the counts are reported either way,
//! so a rejected list cannot hide behind an empty table. The rows keep every contract the save
//! lists, running or ended, and an ended contract can still carry a non-zero annual value, so
//! nothing here is filtered by date.
//!
//! Two things a row's dates look like they should give and do not: a contract's length is
//! `total_value / annual_value`, the way the game's Duration column shows it, because the span
//! between the two dates can differ; and this build can end a row one day *before* it starts,
//! which the layout's minimum row length allows for rather than rejecting the list over.
//!
//! A kind carries a label only where a club's own sponsorship screen named that code on this
//! build, and the save's build rather than the code decides which codes read as what: on FM26 no
//! screen has named one, so every FM26 code is `unknown` and keeps its number.

use std::collections::HashMap;
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, starts_with, u16_at, u32_at};
use crate::clubs::ClubSpan;
use crate::container::{Container, Result};
use crate::finances::{
    day_number, finance_chain_layout_for, locate_finance_chain, searched_record,
    sponsor_chain_layout_for,
};
use crate::info::{Date, SaveInfo, decode_date};
use crate::json;
use crate::layouts::{FinanceChainLayout, SponsorChainLayout};

/// One sponsorship contract of one club, running or ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sponsorship {
    pub club_uid: u32,
    pub club_name: String,
    /// The stored kind code. Only the codes a club's sponsorship screen named carry a label.
    pub kind: u8,
    pub start: Date,
    pub end: Date,
    pub total_value: u32,
    pub annual_value: u32,
    /// `Sponsorship.UNKNOWN_KEYS`: numeric fields with no known meaning, in export order.
    pub flag10: u8,
    pub u15: u16,
    pub b17: u8,
    pub enum18: u8,
    pub b19: u8,
}

impl Sponsorship {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Sponsorship`.
    fn json_line(&self, kind_label: &str) -> String {
        let mut out = String::with_capacity(256);
        json::object(&mut out, |out| {
            out.number("club_uid", u64::from(self.club_uid));
            out.text("club_name", &self.club_name);
            // A coded value exports as its label and the raw code beside it.
            out.text("kind", kind_label);
            out.number("kind_code", u64::from(self.kind));
            out.optional_date("start", Some(self.start));
            out.optional_date("end", Some(self.end));
            out.number("total_value", u64::from(self.total_value));
            out.number("annual_value", u64::from(self.annual_value));
            out.object("unknown", |out| {
                out.number("flag10", u64::from(self.flag10));
                out.number("u15", u64::from(self.u15));
                out.number("b17", u64::from(self.b17));
                out.number("enum18", u64::from(self.enum18));
                out.number("b19", u64::from(self.b19));
            });
        });
        out
    }
}

/// One club's primary sponsor list, whether it passed its checks or not.
///
/// A list that failed keeps its own count so a rejected list is never mistaken for an empty one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SponsorList {
    first_row: i64,
    row_count: u32,
    valid: bool,
    /// Where the prefix's fixed suffix starts, which is right after its counted entries.
    suffix_start: i64,
}

/// The bytes of the balance word the prefix's suffix holds.
const BALANCE_BYTES: i64 = 4;

/// A club's balance on the save's date, read from the suffix of its own sponsor prefix.
///
/// Ported from `fmsave.readers.finances.read_current_balance`. The word sits in the fixed
/// suffix behind the club's monthly finance chain, so it is read only where the build's sponsor
/// layout places it inside that suffix, only when the chain is found, and only when the prefix
/// passes its ownership checks — the rows' own checks decide whether a list is valid, not
/// whether the balance may be read. None means any of those steps found nothing, or the value
/// lies outside the chain layout's balance range.
pub(crate) fn current_balance(
    game_db: &[u8],
    span: ClubSpan,
    chains: &FinanceChainLayout,
    sponsors: &SponsorChainLayout,
) -> Option<i32> {
    let balance_offset = sponsors.balance_offset?;
    // The word must lie inside the suffix, before the primary sponsor count that closes it.
    if !(0..=sponsors.prefix_suffix_bytes - 1 - BALANCE_BYTES).contains(&balance_offset) {
        return None;
    }
    let chain = locate_finance_chain(game_db, span, chains)?;
    let prefix_start = chain.head + chains.row_bytes * i64::from(chain.row_count);
    let list = inspect_sponsor_chain(game_db, prefix_start, span.record_end, sponsors)?;
    // Money here is signed: a club can hold a negative balance, and the same word read unsigned
    // would put it outside every range the layout carries.
    let balance = u32_at(game_db, list.suffix_start + balance_offset)? as i32;
    let (lowest_balance, highest_balance) = chains.balance_range;
    (i64::from(balance) >= lowest_balance && i64::from(balance) <= highest_balance)
        .then_some(balance)
}

/// The sponsorships table of one save, with what the pass counted.
pub struct SponsorshipTable {
    pub sponsorships: Vec<Sponsorship>,
    pub clubs_with_series: u32,
    pub clubs_with_sponsors: u32,
    pub clubs_with_empty_lists: u32,
    pub lists_rejected: u32,
    pub section_ms: f64,
    pub clubs_ms: f64,
    pub search_ms: f64,
    /// The label each stored kind code reads as on this save's build.
    kind_labels: HashMap<u8, String>,
}

impl SponsorshipTable {
    /// Every row's JSON line, in club index order and then the order the club stores them.
    pub fn json_lines(&self) -> Vec<String> {
        self.sponsorships
            .iter()
            .map(|row| {
                let label = self
                    .kind_labels
                    .get(&row.kind)
                    .map(String::as_str)
                    .unwrap_or("unknown");
                row.json_line(label)
            })
            .collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        let named = self
            .sponsorships
            .iter()
            .filter(|row| self.kind_labels.contains_key(&row.kind))
            .count();
        format!(
            "{} sponsorships ({named} of a named kind) from {} club(s) in {:.1} ms: search {:.1} \
             ms, club index {:.1} ms (game_db section {:.1} ms); {} club(s) with a finance \
             series, {} with an empty list, {} list(s) rejected",
            self.sponsorships.len(),
            self.clubs_with_sponsors,
            self.section_ms + self.clubs_ms + self.search_ms,
            self.search_ms,
            self.clubs_ms,
            self.section_ms,
            self.clubs_with_series,
            self.clubs_with_empty_lists,
            self.lists_rejected,
        )
    }
}

/// Read the sponsorships table of one save.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<SponsorshipTable> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<SponsorshipTable> {
    let chains = finance_chain_layout_for(session.info)?;
    let sponsors = sponsor_chain_layout_for(session.info)?;
    let database = session.game_db()?;
    let section_ms = database.elapsed_ms;
    let game_db = database.bytes.as_slice();
    let club_read = session.clubs()?;
    let clubs_ms = club_read.total_ms;
    let started = Instant::now();

    let span_by_club_uid: HashMap<u32, ClubSpan> = club_read
        .index
        .record_spans
        .iter()
        .map(|span| (span.club_uid, *span))
        .collect();
    let kind_labels: HashMap<u8, String> = sponsors
        .kind_names
        .iter()
        .filter_map(|&(code, name)| Some((u8::try_from(code).ok()?, name.to_ascii_lowercase())))
        .collect();
    let mut sponsorships = Vec::new();
    let mut clubs_with_series = 0u32;
    let mut clubs_with_sponsors = 0u32;
    let mut clubs_with_empty_lists = 0u32;
    let mut lists_rejected = 0u32;
    for club in &club_read.index.clubs {
        let Some(span) = span_by_club_uid.get(&club.uid).copied() else {
            continue;
        };
        if !searched_record(&span, chains) {
            continue;
        }
        let Some(chain) = locate_finance_chain(game_db, span, chains) else {
            continue;
        };
        clubs_with_series += 1;
        let prefix_start = chain.head + chains.row_bytes * i64::from(chain.row_count);
        let Some(list) = inspect_sponsor_chain(game_db, prefix_start, span.record_end, sponsors)
        else {
            continue;
        };
        if !list.valid {
            lists_rejected += 1;
            continue;
        }
        if list.row_count == 0 {
            clubs_with_empty_lists += 1;
            continue;
        }
        clubs_with_sponsors += 1;
        for month in 0..list.row_count {
            let at = list.first_row + sponsors.row_bytes * i64::from(month);
            sponsorships.push(
                sponsor_row(game_db, at, sponsors, club.uid, &club.name)
                    .expect("an accepted sponsor list's rows read whole"),
            );
        }
    }
    let search_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(SponsorshipTable {
        sponsorships,
        clubs_with_series,
        clubs_with_sponsors,
        clubs_with_empty_lists,
        lists_rejected,
        section_ms,
        clubs_ms,
        search_ms,
        kind_labels,
    })
}

/// One row as the club stores it, or None when its bytes are not all there.
///
/// Every row of an accepted list has already passed the same reads, so a row that does not read
/// here can only lie outside the section, which the list's own bounds rule out.
fn sponsor_row(
    game_db: &[u8],
    at: i64,
    layout: &SponsorChainLayout,
    club_uid: u32,
    club_name: &str,
) -> Option<Sponsorship> {
    Some(Sponsorship {
        club_uid,
        club_name: club_name.to_owned(),
        kind: byte_at(game_db, at + layout.type_offset)?,
        start: decode_date(game_db, (at + layout.start_offset) as u64)?,
        end: decode_date(game_db, (at + layout.end_offset) as u64)?,
        total_value: u32_at(game_db, at + layout.total_offset)?,
        annual_value: u32_at(game_db, at + layout.annual_offset)?,
        flag10: byte_at(game_db, at + layout.flag10_offset)?,
        u15: u16_at(game_db, at + layout.u15_offset)?,
        b17: byte_at(game_db, at + layout.b17_offset)?,
        enum18: byte_at(game_db, at + layout.enum18_offset)?,
        b19: byte_at(game_db, at + layout.b19_offset)?,
    })
}

/// Whether these four bytes are the prefix's null-date marker or a date the save can read.
fn valid_prefix_date(game_db: &[u8], at: i64, layout: &SponsorChainLayout) -> bool {
    starts_with(game_db, layout.prefix_marker, at)
        || decode_date(game_db, at.max(0) as u64).is_some()
}

/// Whether every row of `first_row..first_row + row_bytes * count` passes its checks.
fn list_rows_check_out(
    game_db: &[u8],
    first_row: i64,
    row_count: u32,
    layout: &SponsorChainLayout,
) -> bool {
    for row in 0..i64::from(row_count) {
        let at = first_row + layout.row_bytes * row;
        let Some(tag) = byte_at(game_db, at) else {
            return false;
        };
        let (Some(flag10), Some(total), Some(annual)) = (
            byte_at(game_db, at + layout.flag10_offset),
            u32_at(game_db, at + layout.total_offset),
            u32_at(game_db, at + layout.annual_offset),
        ) else {
            return false;
        };
        if i64::from(tag) != layout.tag
            || i64::from(flag10) > layout.flag10_maximum
            || i64::from(total) > layout.value_maximum
            || annual > total
        {
            return false;
        }
        let (Some(start), Some(end)) = (
            decode_date(game_db, (at + layout.start_offset) as u64),
            decode_date(game_db, (at + layout.end_offset) as u64),
        ) else {
            return false;
        };
        if day_number(end) - day_number(start) < layout.minimum_row_days {
            return false;
        }
    }
    true
}

/// The club's primary sponsor list, positioned from the finance chain's end, or None when no
/// accounted-for list sits there.
///
/// Every check here gates **ownership** of one list rather than the quality of its rows: the
/// prefix marker, its two dates, the reserved bytes of its counted entries, and the fixed suffix
/// that places the primary count. Only once ownership is established do the rows' own tag, flag,
/// calendar-date and money checks decide whether the list is valid, and a list that fails them
/// keeps its count in the result so coverage cannot hide a rejected list.
fn inspect_sponsor_chain(
    game_db: &[u8],
    search_start: i64,
    record_end: i64,
    layout: &SponsorChainLayout,
) -> Option<SponsorList> {
    if search_start < 0
        || record_end > game_db.len() as i64
        || search_start >= record_end
        || !starts_with(game_db, layout.prefix_marker, search_start)
    {
        return None;
    }
    let count_at = search_start + layout.prefix_count_offset;
    if count_at >= record_end {
        return None;
    }
    if layout
        .prefix_date_offsets
        .iter()
        .any(|&offset| !valid_prefix_date(game_db, search_start + offset, layout))
    {
        return None;
    }
    let entries = i64::from(byte_at(game_db, count_at)?);
    let entries_start = count_at + 1;
    let entries_end = entries_start + entries * layout.prefix_entry_bytes;
    let primary_count_at = entries_end + layout.prefix_suffix_bytes - 1;
    if primary_count_at >= record_end {
        return None;
    }
    for entry in 0..entries {
        let entry_at = entries_start + layout.prefix_entry_bytes * entry;
        if !starts_with(
            game_db,
            layout.prefix_entry_reserved,
            entry_at + layout.prefix_entry_reserved_offset,
        ) {
            return None;
        }
    }
    if layout
        .prefix_suffix_fixed
        .iter()
        .any(|&(offset, expected)| !starts_with(game_db, expected, entries_end + offset))
        || layout
            .prefix_suffix_date_offsets
            .iter()
            .any(|&offset| !valid_prefix_date(game_db, entries_end + offset, layout))
    {
        return None;
    }
    // The count byte sits in front of the first row, so the row run starts one past it.
    let first_row = primary_count_at - layout.count_offset;
    let row_count = u32::from(byte_at(game_db, primary_count_at)?);
    let rejected = SponsorList {
        first_row,
        row_count,
        valid: false,
        suffix_start: entries_end,
    };
    if first_row + layout.row_bytes * i64::from(row_count) > record_end {
        return Some(rejected);
    }
    if row_count == 0 {
        return Some(SponsorList {
            first_row,
            row_count,
            valid: true,
            suffix_start: entries_end,
        });
    }
    if !list_rows_check_out(game_db, first_row, row_count, layout) {
        return Some(rejected);
    }
    Some(SponsorList {
        first_row,
        row_count,
        valid: true,
        suffix_start: entries_end,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finances::{MONTH_DAYS, is_leap, sponsor_chain_layout};
    use crate::layouts::fm26;

    fn fm27_chains() -> &'static FinanceChainLayout {
        crate::finances::finance_chain_layout(27).expect("FM27 registers a finance chain layout")
    }

    fn layout() -> &'static SponsorChainLayout {
        sponsor_chain_layout(27).expect("FM27 registers a sponsor chain layout")
    }

    const SEARCH_START: i64 = 100;
    const RECORD_END: i64 = 400;

    /// One game date word: the day of the year in the low bits, then the year.
    fn write_date(buf: &mut [u8], at: i64, year: u16, month: u8, day: u8) {
        let leap = is_leap(year);
        let mut day_of_year = u16::from(day);
        for (index, days) in MONTH_DAYS.iter().enumerate() {
            if index + 1 < usize::from(month) {
                day_of_year += days + u16::from(index == 1 && leap);
            }
        }
        let at = at as usize;
        buf[at..at + 2].copy_from_slice(&day_of_year.to_le_bytes());
        buf[at + 2..at + 4].copy_from_slice(&year.to_le_bytes());
    }

    /// A club record holding one primary sponsor list with `entries` prefix entries.
    ///
    /// The prefix runs from `SEARCH_START` to its counted entries, the fixed suffix follows
    /// them, and the primary count closes that suffix.
    fn sponsor_buffer(entries: u8) -> Vec<u8> {
        let layout = layout();
        let mut buf = vec![0u8; RECORD_END as usize];
        let start = SEARCH_START as usize;
        buf[start..start + layout.prefix_marker.len()].copy_from_slice(layout.prefix_marker);
        for &offset in layout.prefix_date_offsets {
            write_date(&mut buf, SEARCH_START + offset, 2030, 1, 1);
        }
        let count_at = SEARCH_START + layout.prefix_count_offset;
        buf[count_at as usize] = entries;
        let entries_start = count_at + 1;
        let entries_end = entries_start + i64::from(entries) * layout.prefix_entry_bytes;
        for (offset, expected) in layout.prefix_suffix_fixed {
            let at = (entries_end + offset) as usize;
            buf[at..at + expected.len()].copy_from_slice(expected);
        }
        for &offset in layout.prefix_suffix_date_offsets {
            write_date(&mut buf, entries_end + offset, 2031, 6, 15);
        }
        buf
    }

    /// Where the primary count sits in the buffer `sponsor_buffer` builds.
    fn primary_count_at(entries: u8) -> i64 {
        let count_at = SEARCH_START + layout().prefix_count_offset;
        let entries_end = count_at + 1 + i64::from(entries) * layout().prefix_entry_bytes;
        entries_end + layout().prefix_suffix_bytes - 1
    }

    /// One sponsor row: a running contract of the given length in days.
    fn write_row(buf: &mut [u8], at: i64, tag: u8, days: i64) {
        let layout = layout();
        let at_usize = at as usize;
        buf[at_usize] = tag;
        buf[at_usize + layout.flag10_offset as usize] = 1;
        let total = 1_000_000u32;
        buf[at_usize + layout.total_offset as usize..at_usize + layout.total_offset as usize + 4]
            .copy_from_slice(&total.to_le_bytes());
        let annual = 200_000u32;
        buf[at_usize + layout.annual_offset as usize..at_usize + layout.annual_offset as usize + 4]
            .copy_from_slice(&annual.to_le_bytes());
        // The span between the two dates is what the day rule measures, so a test sets it
        // directly rather than working it out from the values.
        write_date(buf, at + layout.start_offset, 2027, 1, 1);
        let start = day_number(Date {
            year: 2027,
            month: 1,
            day: 1,
        });
        let (year, month, day) = date_from_day_number(start + days);
        write_date(buf, at + layout.end_offset, year, month, day);
    }

    /// The calendar date a day count stands for, for building a row a chosen distance away.
    fn date_from_day_number(days: i64) -> (u16, u8, u8) {
        let january_first = |year| {
            day_number(Date {
                year,
                month: 1,
                day: 1,
            })
        };
        let mut year = 2027u16;
        while days < january_first(year) {
            year -= 1;
        }
        while days
            > day_number(Date {
                year,
                month: 12,
                day: 31,
            })
        {
            year += 1;
        }
        let leap = is_leap(year);
        let mut day_of_year = days - january_first(year) + 1;
        let mut month = 1u8;
        loop {
            let month_days =
                i64::from(MONTH_DAYS[usize::from(month - 1)] + u16::from(month == 2 && leap));
            if day_of_year <= month_days {
                return (year, month, day_of_year as u8);
            }
            day_of_year -= month_days;
            month += 1;
        }
    }

    fn list(buf: &[u8]) -> Option<SponsorList> {
        inspect_sponsor_chain(buf, SEARCH_START, RECORD_END, layout())
    }

    #[test]
    fn a_day_count_matches_the_calendar_across_years_and_leap_days() {
        let days = |year, month, day| day_number(Date { year, month, day });
        assert_eq!(days(2029, 12, 1) - days(2024, 11, 30), 1827);
        assert_eq!(days(2027, 1, 1) - days(2026, 12, 31), 1);
        assert_eq!(days(2028, 3, 1) - days(2028, 2, 28), 2);
        assert_eq!(days(2027, 3, 1) - days(2027, 2, 28), 1);
        assert_eq!(days(2100, 1, 1) - days(2000, 1, 1), 36525);
        // This build can end a contract a day before it starts.
        assert_eq!(days(2024, 11, 29) - days(2024, 11, 30), -1);
    }

    #[test]
    fn an_empty_list_is_decoded_rather_than_missing() {
        let mut buf = sponsor_buffer(0);
        assert_eq!(
            list(&buf),
            Some(SponsorList {
                first_row: primary_count_at(0) + 1,
                row_count: 0,
                valid: true,
                suffix_start: primary_count_at(0) + 1 - layout().prefix_suffix_bytes,
            })
        );
        // One contract, running five years.
        buf[primary_count_at(0) as usize] = 1;
        write_row(&mut buf, primary_count_at(0) + 1, layout().tag as u8, 1827);
        let found = list(&buf).expect("the list is owned by this prefix");
        assert!(found.valid);
        assert_eq!(found.row_count, 1);
    }

    #[test]
    fn a_contract_that_ends_before_it_starts_is_allowed_one_day_only() {
        let mut buf = sponsor_buffer(0);
        buf[primary_count_at(0) as usize] = 2;
        let first_row = primary_count_at(0) + 1;
        write_row(&mut buf, first_row, layout().tag as u8, -1);
        write_row(
            &mut buf,
            first_row + layout().row_bytes,
            layout().tag as u8,
            300,
        );
        assert_eq!(list(&buf).map(|found| found.valid), Some(true));
        write_row(&mut buf, first_row, layout().tag as u8, -2);
        assert_eq!(list(&buf).map(|found| found.valid), Some(false));
    }

    #[test]
    fn a_row_that_fails_its_checks_keeps_the_lists_count() {
        let mut buf = sponsor_buffer(0);
        buf[primary_count_at(0) as usize] = 3;
        let first_row = primary_count_at(0) + 1;
        for row in 0..3 {
            write_row(
                &mut buf,
                first_row + layout().row_bytes * row,
                layout().tag as u8,
                400,
            );
        }
        // A row tag the layout does not name takes the whole list with it.
        buf[(first_row + layout().row_bytes * 2) as usize] = 9;
        assert_eq!(
            list(&buf),
            Some(SponsorList {
                first_row,
                row_count: 3,
                valid: false,
                suffix_start: primary_count_at(0) + 1 - layout().prefix_suffix_bytes,
            })
        );
    }

    #[test]
    fn a_prefix_that_fails_its_own_checks_owns_no_list() {
        let empty = sponsor_buffer(0);
        // No marker where a chain's successor would start.
        let mut wrong_marker = empty.clone();
        wrong_marker[SEARCH_START as usize] = 0;
        assert_eq!(list(&wrong_marker), None);
        // An entry whose reserved bytes are not the ones every measured prefix carries.
        let mut entries = sponsor_buffer(1);
        entries[(SEARCH_START + layout().prefix_count_offset + 1) as usize
            + layout().prefix_entry_reserved_offset as usize] = 7;
        assert_eq!(list(&entries), None);
        // A suffix whose fixed bytes differ says the count is not where this reader looks.
        let mut wrong_suffix = empty;
        let at = (primary_count_at(0) - layout().prefix_suffix_bytes + 1 + 20) as usize;
        wrong_suffix[at] = 0;
        assert_eq!(list(&wrong_suffix), None);
    }

    #[test]
    fn a_balance_is_read_only_where_the_layout_places_it_inside_the_suffix() {
        // Every FM26 build so far places no balance word, so no club of one has a balance.
        let span = ClubSpan {
            club_uid: 1,
            record_start: 0,
            record_end: 4_000,
            team_list_end: None,
        };
        let game_db = vec![0u8; 4_000];
        assert_eq!(fm26::SPONSOR_CHAINS.balance_offset, None);
        assert_eq!(
            current_balance(&game_db, span, &fm26::FINANCE_CHAINS, &fm26::SPONSOR_CHAINS),
            None
        );
        // A word that would run into the primary count that closes the suffix is not read, so
        // a layout that puts it there leaves the balance empty rather than reporting the count.
        let mut past_the_end = layout().clone();
        past_the_end.balance_offset = Some(past_the_end.prefix_suffix_bytes - BALANCE_BYTES);
        assert_eq!(
            current_balance(&game_db, span, fm27_chains(), &past_the_end),
            None
        );
    }

    #[test]
    fn a_row_exports_its_kind_code_dates_and_unknowns() {
        let row = Sponsorship {
            club_uid: 77,
            club_name: "Argentinos Juniors".to_owned(),
            kind: 4,
            start: Date {
                year: 2027,
                month: 1,
                day: 1,
            },
            end: Date {
                year: 2031,
                month: 1,
                day: 1,
            },
            total_value: 268_332,
            annual_value: 67_083,
            flag10: 1,
            u15: 6094,
            b17: 0,
            enum18: 0,
            b19: 0,
        };
        assert_eq!(
            row.json_line("general"),
            "{\"club_uid\":77,\"club_name\":\"Argentinos Juniors\",\"kind\":\"general\",\
             \"kind_code\":4,\"start\":\"2027-01-01\",\"end\":\"2031-01-01\",\
             \"total_value\":268332,\"annual_value\":67083,\
             \"unknown\":{\"flag10\":1,\"u15\":6094,\"b17\":0,\"enum18\":0,\"b19\":0}}"
        );
    }
    #[test]
    fn the_2721_managed_balance_and_sponsorships_share_the_shifted_suffix() {
        let info = crate::info::fixture_2721();
        let measured = crate::finances::sponsor_chain_layout_for(&info).unwrap();
        let managed = crate::managed_clubs::managed_club_layouts_for(&info).unwrap();
        assert!(std::ptr::eq(measured, managed.sponsors));
        assert_eq!(managed.sponsors.balance_offset, Some(27));
        let mut buf = sponsor_buffer(0);
        let suffix = (SEARCH_START + layout().prefix_count_offset + 1) as usize;
        buf.splice(suffix + 22..suffix + 22, [0x77; 5]);
        buf[suffix + 27..suffix + 31].copy_from_slice(&1234i32.to_le_bytes());
        buf[suffix + 72] = 1;
        write_row(&mut buf, (suffix + 73) as i64, measured.tag as u8, 365);
        let found = inspect_sponsor_chain(&buf, SEARCH_START, RECORD_END, measured).unwrap();
        assert!(found.valid);
        assert_eq!(found.row_count, 1);
        assert_eq!(found.first_row, (suffix + 73) as i64);
        assert!(list(&buf).is_none());
    }
}
