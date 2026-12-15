//! The `managed-clubs` table: the club run by the save's first human manager.
//!
//! Ported from `fmsave`'s `readers/managed.py`, quirks included. The `humans` section names the
//! first human manager by a **selector**, which is his person id plus one. Two independent
//! routes link that manager to a club:
//!
//! - **Route 1** finds the contract chain records in `game_db` that carry the selector. A hit of
//!   the four selector bytes counts only where the layout's record tag sits `selector_offset`
//!   bytes in front of it, so a person id that happens to appear inside other data is not a
//!   record. Each hit is decoded by the shared contract decoder, and the club of the **best**
//!   record is the answer: records whose team resolves to no club, and records whose end date is
//!   before the in-game date, are skipped; a record with a parsed tail beats one without, then a
//!   later end beats an earlier or missing one, and file order wins a tie.
//! - **Route 2** looks through the strings of `save_game_summary` for a club's short name
//!   directly followed by that club's uid. The string that ends exactly where the short name's
//!   length word starts is the manager's name, which is the only place this table gets a name
//!   from: no record in `game_db` stores it.
//!
//! Route 1 is the primary answer and route 2 checks it. A summary that links the manager to a
//! club other than the one his contract names is an error rather than a guess, and so is a
//! summary that links him to more than one club when no contract names any. With neither route
//! finding a club — a manager between jobs, for one — the table is empty, not a row of nulls.
//! Only the first human manager is ever read, even when the save counts more.
//!
//! The manager's staff uid comes from the person header in `game_db` that stores the person id
//! followed by a **doubled** uid: the one header gives its uid, and several give the uid of the
//! only one whose object kind is the human manager's. A person id stored beside anything else is
//! not that header, which is why a bare search for the id would name the wrong person.
//!
//! The club's current balance sits in the fixed suffix of the sponsor prefix behind the club's
//! own monthly finance chain, so it is read only on a build whose sponsor layout places it
//! (every FM26 build so far places none) and only when that prefix passes its ownership checks.
//! The record searched is the span the club index publishes, which is the same span the finance,
//! sponsorship and facility readers search. The scouting budget is read out of `humans` — only
//! when exactly one marker carries a non-zero budget, and the pair passes the layout's own bounds
//! — and only on a save with a **single** human manager: with several, the reader has no way to
//! tell whose budget it is.

use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, find_bytes, starts_with, u16_at, u32_at};
use crate::clubs::{Club, ClubIndex};
use crate::container::{Container, Error, Result};
use crate::contracts::chain::ContractDecoder;
use crate::info::{Date, SaveInfo, decode_date};
use crate::json;
use crate::layouts::{
    ContractLayout, FinanceChainLayout, HumansLayout, SponsorChainLayout, StaffLayout,
    SummaryStringsLayout, fm26, fm27,
};
use crate::scan::MISSING_REFERENCE;
use crate::sponsorships::current_balance;

/// The section the human managers are named in.
const HUMANS_SECTION: &str = "humans";
/// The section the save's own summary strings are stored in.
const SAVE_SUMMARY_SECTION: &str = "save_game_summary";

/// The bytes a stored length word or a dated word takes.
const WORD_BYTES: i64 = 4;

/// The stored selector of a human manager, and the person-id-like values that name nobody.
const NO_PERSON_UIDS: [u32; 2] = [0, MISSING_REFERENCE];

/// One managed club: the row the table publishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedClub {
    pub club_uid: u32,
    pub club_name: String,
    pub club_short_name: String,
    /// The manager's name as the save summary stores it beside the club, when it does.
    pub manager_name: Option<String>,
    /// The uid of the manager's own person header, when it can be identified exactly.
    pub manager_staff_uid: Option<u32>,
    /// The club's balance on the save's date, from the sponsor prefix behind its finance chain.
    pub balance: Option<i32>,
    /// The season's scouting budget, which stays put while what is left of it falls.
    pub scouting_budget: Option<u32>,
    /// What is left of [`Self::scouting_budget`]; absent exactly when that is.
    pub scouting_budget_remaining: Option<u32>,
}

impl ManagedClub {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `ManagedClub`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(192);
        json::object(&mut out, |out| {
            out.number("club_uid", u64::from(self.club_uid));
            out.text("club_name", &self.club_name);
            out.text("club_short_name", &self.club_short_name);
            out.optional_text("manager_name", self.manager_name.as_deref());
            out.optional_number("manager_staff_uid", self.manager_staff_uid.map(u64::from));
            out.optional_signed("balance", self.balance.map(i64::from));
            out.optional_number("scouting_budget", self.scouting_budget.map(u64::from));
            out.optional_number(
                "scouting_budget_remaining",
                self.scouting_budget_remaining.map(u64::from),
            );
        });
        out
    }
}

/// The managed club of one save: no row, or exactly one.
pub struct ManagedClubTable {
    pub clubs: Vec<ManagedClub>,
    /// How many human managers the save counts, whether or not one holds a club.
    pub human_count: u32,
    /// Whether the contract route found a club.
    pub route_one_resolved: u32,
    /// Whether the summary route found a club.
    pub route_two_resolved: u32,
    pub sections_ms: f64,
    pub resolve_ms: f64,
}

impl ManagedClubTable {
    /// Every row's JSON line: one, or none.
    pub fn json_lines(&self) -> Vec<String> {
        self.clubs.iter().map(ManagedClub::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        format!(
            "{} managed club(s) from {} human manager(s), {} contract(s) and {} summary link(s) \
             in {:.1} ms: resolve {:.1} ms (sections {:.1} ms)",
            self.clubs.len(),
            self.human_count,
            self.route_one_resolved,
            self.route_two_resolved,
            self.sections_ms + self.resolve_ms,
            self.resolve_ms,
            self.sections_ms,
        )
    }
}

/// The layouts the managed-club reader uses, for one game edition.
#[derive(Debug, Clone, Copy)]
pub struct ManagedClubLayouts {
    pub humans: &'static HumansLayout,
    pub staff: &'static StaffLayout,
    pub summary_strings: &'static SummaryStringsLayout,
    pub contracts: &'static ContractLayout,
    pub chains: &'static FinanceChainLayout,
    pub sponsors: &'static SponsorChainLayout,
}

/// The managed-club layouts of a game edition, or None for an edition this reader does not
/// carry.
pub fn managed_club_layouts(major: u16) -> Option<ManagedClubLayouts> {
    match major {
        26 => Some(ManagedClubLayouts {
            humans: &fm26::HUMANS,
            staff: &fm26::STAFF,
            summary_strings: &fm26::SUMMARY_STRINGS,
            contracts: &fm26::CONTRACTS,
            chains: &fm26::FINANCE_CHAINS,
            sponsors: &fm26::SPONSOR_CHAINS,
        }),
        27 => Some(ManagedClubLayouts {
            humans: &fm27::HUMANS,
            staff: &fm27::STAFF,
            summary_strings: &fm27::SUMMARY_STRINGS,
            contracts: &fm27::CONTRACTS,
            chains: &fm27::FINANCE_CHAINS,
            sponsors: &fm27::SPONSOR_CHAINS,
        }),
        _ => None,
    }
}

/// The managed-club layouts of the save's game, or the error `fm` reports when it carries none.
pub fn managed_club_layouts_for(info: &SaveInfo) -> Result<ManagedClubLayouts> {
    let mut layouts = info
        .game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(managed_club_layouts)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no managed-club layouts for",
                info.game
            ))
        })?;
    layouts.sponsors = crate::finances::sponsor_chain_layout_for(info)?;
    Ok(layouts)
}

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("{HUMANS_SECTION}: {message}"))
}

/// One string found in `save_game_summary`: where its length word starts and its text ends.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SummaryString {
    length_offset: i64,
    end_offset: i64,
    text: String,
}

/// Every non-overlapping length-prefixed string of the summary, in file order.
///
/// A length word is accepted only when its length is inside the layout's range, the text fits
/// inside the section, it decodes as UTF-8 and no character falls below the layout's floor.
/// Failing that the walk advances one byte, so a string is found at any offset rather than only
/// at the offsets a previous string's end happened to leave.
fn scan_summary_strings(summary: &[u8], layout: &SummaryStringsLayout) -> Vec<SummaryString> {
    let (shortest_length, longest_length) = layout.string_length_range;
    let summary_length = summary.len() as i64;
    let last_length_offset = summary_length - WORD_BYTES;
    let mut found = Vec::new();
    let mut offset = layout.strings_start_offset.max(0);
    while offset <= last_length_offset {
        let Some(text_length) = u32_at(summary, offset) else {
            break;
        };
        let text_start = offset + WORD_BYTES;
        let text_end = text_start + i64::from(text_length);
        let length = i64::from(text_length);
        if (shortest_length..=longest_length).contains(&length) && text_end <= summary_length {
            let bytes = &summary[text_start as usize..text_end as usize];
            if let Ok(text) = std::str::from_utf8(bytes)
                && text
                    .chars()
                    .all(|character| i64::from(u32::from(character)) >= layout.lowest_code_point)
            {
                found.push(SummaryString {
                    length_offset: offset,
                    end_offset: text_end,
                    text: text.to_owned(),
                });
                offset = text_end;
                continue;
            }
        }
        offset += 1;
    }
    found
}

/// A club short name in the summary followed by its club's uid, and the name beside it.
#[derive(Debug, Clone)]
struct SummaryLink<'a> {
    club: &'a Club,
    manager_name: Option<String>,
}

/// Route 2: every summary string that is followed by the uid of a club with that short name.
///
/// The manager's name is the string that ends exactly where the short name's length word
/// starts — in the saves measured the summary reads `<manager name><club short name><club uid>`
/// — and a string that does not touch the short name leaves it unnamed rather than borrowing
/// somebody else's name.
fn summary_links<'a>(
    summary: &[u8],
    layout: &SummaryStringsLayout,
    clubs: &'a ClubIndex,
) -> Vec<SummaryLink<'a>> {
    let summary_length = summary.len() as i64;
    let mut links = Vec::new();
    let mut previous: Option<SummaryString> = None;
    for found in scan_summary_strings(summary, layout) {
        let uid_offset = found.end_offset;
        if uid_offset + WORD_BYTES <= summary_length {
            let club = u32_at(summary, uid_offset).and_then(|uid| clubs.club(uid));
            if let Some(club) = club
                && club.short_name == found.text
            {
                let manager_name = previous
                    .as_ref()
                    .filter(|earlier| earlier.end_offset == found.length_offset)
                    .map(|earlier| earlier.text.clone());
                links.push(SummaryLink { club, manager_name });
            }
        }
        previous = Some(found);
    }
    links
}

/// Route 1: the club of the best chain record carrying `selector`, or None.
///
/// A hit of the selector counts only when the record tag sits `selector_offset` bytes before it.
/// Records whose team resolves to no club, and records whose end date is before `clock`, are
/// skipped; a record without a parsed tail or without an end date is kept. Of the rest, a record
/// with a parsed tail beats one without, then a later end beats an earlier or missing one, and
/// the first in file order wins a tie.
///
/// # Errors
///
/// A matching chain record that runs past the end of `game_db` is an error, as it is in the
/// reference: the bytes there are not a record the reader can vouch for.
fn chain_record_club<'a>(
    game_db: &[u8],
    selector: u32,
    clubs: &'a ClubIndex,
    clock: Date,
    layout: &ContractLayout,
) -> Result<Option<&'a Club>> {
    let decoder = ContractDecoder::new(layout, clubs);
    let selector_bytes = selector.to_le_bytes();
    let tag_distance = layout.selector_offset;
    let game_db_length = game_db.len() as i64;
    // A record's date that did not read sorts below every real date, as `date.min` does.
    let earliest = Date {
        year: 1,
        month: 1,
        day: 1,
    };
    let mut best: Option<(&Club, (bool, Date))> = None;
    let mut from = tag_distance;
    while let Some(hit) = find_bytes(game_db, &selector_bytes, from, game_db_length) {
        let tag_offset = hit - tag_distance;
        if starts_with(game_db, layout.tag, tag_offset) {
            let record = decoder.decode_chain_record(game_db, tag_offset)?;
            let club = record.club_uid.and_then(|uid| clubs.club(uid));
            let kept = record.end.is_none_or(|end| end >= clock);
            if let (Some(club), true) = (club, kept) {
                let rank = (record.has_terms(), record.end.unwrap_or(earliest));
                if best.is_none_or(|(_, best_rank)| rank > best_rank) {
                    best = Some((club, rank));
                }
            }
        }
        from = hit + 1;
    }
    Ok(best.map(|(club, _rank)| club))
}

/// The uid of the person header for person id `selector - 1`, or None.
///
/// A header is the person id followed by a doubled uid that is neither 0 nor `FFFFFFFF`. One
/// header gives its uid; several give the uid of the only one whose object kind is the human
/// manager's. No header, or several with no single human one, gives None.
fn manager_staff_uid(
    game_db: &[u8],
    selector: u32,
    humans: &HumansLayout,
    staff: &StaffLayout,
) -> Option<u32> {
    // The header's two uids must lie inside the section to be read as one header at all.
    let header_extent =
        (humans.person_uid_offset + WORD_BYTES).max(humans.person_uid_copy_offset + WORD_BYTES);
    let last_header_offset = game_db.len() as i64 - header_extent;
    let person_id_bytes = selector.wrapping_sub(1).to_le_bytes();
    let game_db_length = game_db.len() as i64;
    let human_kind = Some(staff.human_kind);
    let mut found_uids = Vec::new();
    let mut human_uids = Vec::new();
    let mut from = 0;
    while let Some(hit) = find_bytes(game_db, &person_id_bytes, from, game_db_length) {
        if hit > last_header_offset {
            break;
        }
        let (Some(person_uid), Some(person_uid_copy)) = (
            u32_at(game_db, hit + humans.person_uid_offset),
            u32_at(game_db, hit + humans.person_uid_copy_offset),
        ) else {
            from = hit + 1;
            continue;
        };
        if person_uid == person_uid_copy && !NO_PERSON_UIDS.contains(&person_uid) {
            found_uids.push(person_uid);
            if byte_at(game_db, hit + staff.kind_offset).map(i64::from) == human_kind {
                human_uids.push(person_uid);
            }
        }
        from = hit + 1;
    }
    match found_uids.as_slice() {
        [uid] => Some(*uid),
        _ if human_uids.len() == 1 => Some(human_uids[0]),
        _ => None,
    }
}

/// (human count, first human manager's selector), or None when the save lists no human.
///
/// # Errors
///
/// The section ends before the count or the selector.
fn first_human(humans: &[u8], layout: &HumansLayout) -> Result<Option<(u32, u32)>> {
    let human_count = u16_at(humans, layout.human_count_offset).ok_or_else(|| {
        Error::Corrupt(format!(
            "{HUMANS_SECTION}: the section ends before the human count"
        ))
    })?;
    if human_count == 0 {
        return Ok(None);
    }
    let selector = u32_at(humans, layout.first_selector_offset).ok_or_else(|| {
        Error::Corrupt(format!(
            "{HUMANS_SECTION}: the section ends before the first human's selector"
        ))
    })?;
    Ok(Some((u32::from(human_count), selector)))
}

/// (the season's scouting budget, what is left of it), or None.
///
/// Every hit of the layout's marker with a valid date in front of it is a candidate. The pair
/// comes back only when exactly one candidate holds a non-zero budget and that pair passes the
/// layout's checks: no candidate, a budget of zero, or two candidates with money give None, as
/// does a build whose layout has no marker. Never raises.
fn scouting_budget(humans: &[u8], layout: &HumansLayout) -> Option<(u32, u32)> {
    let marker = layout.scouting_budget_marker;
    if marker.is_empty() {
        return None;
    }
    let word_offsets = [
        layout.scouting_date_offset,
        layout.scouting_budget_offset,
        layout.scouting_remaining_offset,
    ];
    let humans_length = humans.len() as i64;
    let last_word_offset = humans_length - WORD_BYTES;
    let mut found: Option<(u32, u32)> = None;
    let mut from = 0;
    while let Some(hit) = find_bytes(humans, marker, from, humans_length) {
        let words_fit = word_offsets
            .iter()
            .all(|&offset| (0..=last_word_offset).contains(&(hit + offset)));
        let date_at = hit + layout.scouting_date_offset;
        if words_fit && date_at >= 0 && decode_date(humans, date_at as u64).is_some() {
            let (Some(budget), Some(remaining)) = (
                u32_at(humans, hit + layout.scouting_budget_offset),
                u32_at(humans, hit + layout.scouting_remaining_offset),
            ) else {
                from = hit + 1;
                continue;
            };
            if budget != 0 {
                if found.is_some() {
                    return None;
                }
                found = Some((budget, remaining));
            }
        }
        from = hit + 1;
    }
    let (budget, remaining) = found?;
    if i64::from(budget) > layout.scouting_budget_maximum || remaining > budget {
        return None;
    }
    Some((budget, remaining))
}

/// Read the managed club of one open save.
pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<ManagedClubTable> {
    let layouts = managed_club_layouts_for(session.info)?;
    // Chain records are ranked by whether their end date has passed, so a save whose clock does
    // not read cannot be answered at all.
    let Some(clock) = session.info.game_date else {
        return Err(Error::Corrupt(
            "the save's in-game date is unreadable, so contract chain records cannot be decoded"
                .into(),
        ));
    };
    let started = Instant::now();
    let humans = session.container.section(HUMANS_SECTION)?;
    let summary = session.container.section(SAVE_SUMMARY_SECTION)?;
    let database = session.game_db()?;
    let game_db = database.bytes.as_slice();
    let sections_ms = database.elapsed_ms + started.elapsed().as_secs_f64() * 1000.0;
    let clubs = &session.clubs()?.index;

    let started = Instant::now();
    let Some((human_count, selector)) = first_human(&humans, layouts.humans)? else {
        return Ok(ManagedClubTable {
            clubs: Vec::new(),
            human_count: 0,
            route_one_resolved: 0,
            route_two_resolved: 0,
            sections_ms,
            resolve_ms: started.elapsed().as_secs_f64() * 1000.0,
        });
    };
    let has_person_id = !NO_PERSON_UIDS.contains(&selector);
    let chain_club = if has_person_id {
        chain_record_club(game_db, selector, clubs, clock, layouts.contracts)?
    } else {
        None
    };
    let links = summary_links(&summary, layouts.summary_strings, clubs);
    let mut linked_club_uids: Vec<u32> = links.iter().map(|link| link.club.uid).collect();
    linked_club_uids.sort_unstable();
    linked_club_uids.dedup();
    let route_one_resolved = u32::from(chain_club.is_some());
    let route_two_resolved = u32::from(!linked_club_uids.is_empty());

    let (club, manager_name) = match chain_club {
        Some(chain_club) => {
            let agreeing: Vec<&SummaryLink<'_>> = links
                .iter()
                .filter(|link| link.club.uid == chain_club.uid)
                .collect();
            let has_other_links = agreeing.len() < links.len();
            // With one human manager every other link contradicts his contract; with several,
            // only a summary that names none of them does.
            if has_other_links && (human_count == 1 || agreeing.is_empty()) {
                return Err(layout_mismatch(format!(
                    "the first human manager's contract names club uid {}, but the save summary \
                     links the manager to club uid {}",
                    chain_club.uid,
                    linked_club_uids
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(", "),
                )));
            }
            let manager_name = agreeing.first().and_then(|link| link.manager_name.clone());
            (chain_club, manager_name)
        }
        None if linked_club_uids.len() == 1 => {
            let link = &links[0];
            (link.club, link.manager_name.clone())
        }
        None if !linked_club_uids.is_empty() => {
            return Err(layout_mismatch(format!(
                "no contract links the first human manager to a club, and the save summary links \
                 the manager to {} clubs",
                linked_club_uids.len(),
            )));
        }
        None => {
            return Ok(ManagedClubTable {
                clubs: Vec::new(),
                human_count,
                route_one_resolved,
                route_two_resolved,
                sections_ms,
                resolve_ms: started.elapsed().as_secs_f64() * 1000.0,
            });
        }
    };

    let manager_staff_uid = if has_person_id {
        manager_staff_uid(game_db, selector, layouts.humans, layouts.staff)
    } else {
        None
    };
    // The record spans are searched only where a build places the balance, as in the reference.
    let balance = if layouts.sponsors.balance_offset.is_some() {
        clubs
            .record_spans
            .iter()
            .find(|span| span.club_uid == club.uid)
            .copied()
            .and_then(|span| current_balance(game_db, span, layouts.chains, layouts.sponsors))
    } else {
        None
    };
    let scouting = if human_count == 1 {
        scouting_budget(&humans, layouts.humans)
    } else {
        None
    };
    let managed_club = ManagedClub {
        club_uid: club.uid,
        club_name: club.name.clone(),
        club_short_name: club.short_name.clone(),
        manager_name,
        manager_staff_uid,
        balance,
        scouting_budget: scouting.map(|(budget, _remaining)| budget),
        scouting_budget_remaining: scouting.map(|(_budget, remaining)| remaining),
    };
    Ok(ManagedClubTable {
        clubs: vec![managed_club],
        human_count,
        route_one_resolved,
        route_two_resolved,
        sections_ms,
        resolve_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

/// Read the managed club of a save from its container, without a shared session.
pub fn read(container: &Container, info: &SaveInfo) -> Result<ManagedClubTable> {
    read_from(&ReadSession::with_rules(container, info, false))
}

#[cfg(test)]
mod tests;
