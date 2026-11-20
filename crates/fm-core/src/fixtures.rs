//! The `fixtures` table: the career's fixture calendar, with a score wherever the save holds one.
//!
//! Ported from `fmsave`'s `readers/fixtures.py` and the parts of `readers/span.py`,
//! `readers/stages.py`, `readers/results.py` and `readers/match_summaries.py` it joins
//! through, quirks included. Three things make this table unlike the others.
//!
//! **Its records are not in a named section.** The calendar sits in the unnamed run of frames
//! the directory leaves between `non_pl_hist_ls` and `humans`, so it is streamed one frame at a
//! time through the container's region API rather than borrowed as a section. A record can
//! straddle a frame boundary, so each window carries the last 64 KiB of the one before it.
//!
//! **The save holds several copies of the calendar.** They are told apart by the distance
//! between consecutive records: a gap of more than `cluster_gap_bytes` starts a new run, and
//! only the run holding the most records is the career's calendar. One of the other runs is a
//! fixed block of template matches dated years before the clock, so keeping it would put the
//! same phantom matches on every career; what the drop costs is counted rather than left
//! silent, because a few of the dropped records repeat no kept one.
//!
//! File order is neither sorted nor a rotation of a sorted order, so the kept run is sorted
//! here rather than trusted. The sort is total — date, kick-off, then the two team ids — so two
//! saves of one career list the same matches in the same order. A record whose date does not
//! decode sorts last and one whose slot names no time sorts first within its day, so neither
//! leaves the order resting on file position.
//!
//! **The score is the one field a calendar record does not carry.** It has three sources that
//! disagree in a defined order: stage-keyed result records (in the span and in four named
//! sections), owned match summaries, and scores counted in the calendar's own stream. Every one
//! of them is joined by date and both team ids; a match whose key fits more than one fixture
//! gets no score at all rather than a guessed one, a match the calendar does not mark played
//! never receives one, and two copies of one score that disagree leave the match unscored
//! instead of letting arrival order settle it. A source may therefore fill less than it reads,
//! and the narrower rule is applied where the value is written.
//!
//! Every join goes through an index another reader built: the club index for both teams, the
//! stage table for the competition, and the stadium table for the ground. A stage the stage
//! table does not hold leaves its competition fields empty, and a ground the stadium table does
//! not hold leaves its uid empty, rather than being guessed at.
//!
//! The stage table is walked here rather than in a module of its own: this reader is the only
//! one of the ported tables that joins through a stage, and a module with one caller would be a
//! second place to keep the same walk right.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::clubs::{self, ClubIndex};
use crate::competition_rules::blocks::RulesBlock;
use crate::container::{Container, Error, Result};
use crate::info::{Date, SaveInfo};
use crate::json::{self, JsonObject};
use crate::layouts::{
    FixtureCalendarLayout, LeagueTableLayout, MatchSummaryLayout, RulesPreambleLayout, StageResultLayout,
    StageTableLayout, fm26, fm27,
};
use crate::league_tables::blocks::Block;
use crate::scan::MISSING_REFERENCE;
use crate::stadiums;

mod calendar;
mod results;
mod span;

use calendar::RawFixture;
use results::{RawStageResult, ScorePair, SummaryKey, SummaryScores, locate_match_summary_scores, locate_stage_results, result_in_scope};
use span::{SpanRecords, scan_span};

/// The unnamed region of frames the fixture calendar, the league-table blocks and the result
/// records share. It carries no schema number, so its readers locate records by markers.
pub const SPAN_REGION: &str = "unlisted_after_non_pl_hist_ls";

/// The low bits of a stored game date hold the day of the year, the high bits a time slot.
const DAY_OF_YEAR_MASK: u16 = 0x1FF;
const TIME_SLOT_SHIFT: u16 = 9;
const EARLIEST_GAME_YEAR: u16 = 1901;
const LATEST_GAME_YEAR: u16 = 2200;
const MINUTES_PER_DAY: i64 = 24 * 60;

fn byte_at(buf: &[u8], at: i64) -> Option<u8> {
    usize::try_from(at).ok().and_then(|at| buf.get(at).copied())
}

fn u16_at(buf: &[u8], at: i64) -> Option<u16> {
    let at = usize::try_from(at).ok()?;
    Some(u16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(buf: &[u8], at: i64) -> Option<u32> {
    let at = usize::try_from(at).ok()?;
    Some(u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(buf: &[u8], at: i64) -> Option<u64> {
    let at = usize::try_from(at).ok()?;
    Some(u64::from_le_bytes(buf.get(at..at + 8)?.try_into().ok()?))
}

fn slice_at(buf: &[u8], from: i64, length: i64) -> Option<&[u8]> {
    let from = usize::try_from(from).ok()?;
    let length = usize::try_from(length).ok()?;
    buf.get(from..from + length)
}

fn is_leap_year(year: u16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// The calendar date a stored day of the year stands for; `day_of_year` must already be within
/// the year's length.
///
/// A ground date keeps its own copy of this arithmetic in `stadiums` because it accepts years a
/// game date does not; every date the save plays a match on goes through here.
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

/// A 4-byte game date, or None for the null date and for malformed values.
fn game_date(buf: &[u8], at: i64) -> Option<Date> {
    date_from_words(u16_at(buf, at)?, u16_at(buf, at + 2)?)
}

/// The date two stored words stand for: the day of the year and the time slot in the first,
/// the year in the second.
fn date_from_words(packed: u16, year: u16) -> Option<Date> {
    let day_of_year = packed & DAY_OF_YEAR_MASK;
    if !(EARLIEST_GAME_YEAR..=LATEST_GAME_YEAR).contains(&year) {
        return None;
    }
    let days_in_year = if is_leap_year(year) { 366 } else { 365 };
    if day_of_year == 0 || day_of_year > days_in_year {
        return None;
    }
    Some(date_from_day_of_year(year, day_of_year))
}

/// The minutes past midnight a record's kick-off slot names, or None when it lands past
/// midnight and so names no time of day.
fn kick_off_minutes(packed_kick_off: u16, layout: &FixtureCalendarLayout) -> Option<u32> {
    let slot = i64::from(packed_kick_off >> TIME_SLOT_SHIFT);
    let minutes = (slot + layout.kick_off_slot_offset) * layout.kick_off_slot_minutes;
    if !(0..MINUTES_PER_DAY).contains(&minutes) {
        return None;
    }
    Some(minutes as u32)
}

/// A date as one comparable number, so a date can key a map without a hash of its own.
fn date_key(date: Date) -> u32 {
    u32::from(date.year) * 10_000 + u32::from(date.month) * 100 + u32::from(date.day)
}

/// The layouts of one game edition that the calendar and its joins are read with.
pub struct FixtureLayouts {
    pub calendar: &'static FixtureCalendarLayout,
    pub tables: &'static LeagueTableLayout,
    pub results: &'static StageResultLayout,
    pub stages: &'static StageTableLayout,
    pub summaries: &'static MatchSummaryLayout,
}

/// The fixture layouts of a game edition, or None for an edition this reader does not carry.
pub fn fixture_layouts(major: u16) -> Option<FixtureLayouts> {
    match major {
        26 => Some(FixtureLayouts {
            calendar: &fm26::FIXTURE_CALENDAR,
            tables: &fm26::LEAGUE_TABLES,
            results: &fm26::STAGE_RESULTS,
            stages: &fm26::STAGE_TABLE,
            summaries: &fm26::MATCH_SUMMARIES,
        }),
        27 => Some(FixtureLayouts {
            calendar: &fm27::FIXTURE_CALENDAR,
            tables: &fm27::LEAGUE_TABLES,
            results: &fm27::STAGE_RESULTS,
            stages: &fm27::STAGE_TABLE,
            summaries: &fm27::MATCH_SUMMARIES,
        }),
        _ => None,
    }
}

/// The fixture layouts of the save's game, or the error `fm` reports when it carries none.
pub fn fixture_layouts_for(info: &SaveInfo) -> Result<FixtureLayouts> {
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(fixture_layouts)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no fixture layouts for",
                info.game
            ))
        })
}

/// One stage row's fields the calendar joins through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StageInfo {
    competition_id: Option<u32>,
    round_code: Option<u32>,
}

/// Every stage row, keyed by stage id: the one lookup a fixture's competition is reached by.
struct StageIndex {
    stage_by_id: HashMap<u32, StageInfo>,
    gaps: u64,
}

/// Whether a stage row starts at `row_offset`: the id stored twice, in range, after a zero byte,
/// and stating either the id before it or the missing reference.
fn stage_row_decodes(
    game_db: &[u8],
    row_offset: i64,
    layout: &StageTableLayout,
    buffer_length: i64,
) -> bool {
    if row_offset < 0 || row_offset + layout.row_bytes > buffer_length {
        return false;
    }
    let (Some(previous), Some(stage_id), Some(stage_id_copy), Some(zero)) = (
        u32_at(game_db, row_offset + layout.previous_stage_id_offset),
        u32_at(game_db, row_offset + layout.stage_id_offset),
        u32_at(game_db, row_offset + layout.stage_id_copy_offset),
        byte_at(game_db, row_offset + layout.zero_byte_offset),
    ) else {
        return false;
    };
    if zero != 0 || stage_id_copy != stage_id {
        return false;
    }
    let (lowest, highest) = layout.stage_id_exclusive_range;
    if !(lowest < i64::from(stage_id) && i64::from(stage_id) < highest) {
        return false;
    }
    previous == MISSING_REFERENCE || (stage_id > 0 && previous == stage_id - 1)
}

fn stage_chain_starts_here(
    game_db: &[u8],
    row_offset: i64,
    layout: &StageTableLayout,
    buffer_length: i64,
) -> bool {
    (0..layout.chain_rows).all(|step| {
        stage_row_decodes(
            game_db,
            row_offset + step * layout.row_bytes,
            layout,
            buffer_length,
        )
    })
}

/// How many rows of the chain from here hold the id one above the row before.
///
/// A chain can also decode one byte out of step with the real rows: both copies of the id shift
/// together, so every id reads as the real one times 256 and still passes. Real stage ids step
/// up by one, so the chain that does is the table.
fn stage_chain_id_steps(game_db: &[u8], row_offset: i64, layout: &StageTableLayout) -> usize {
    let mut steps = 0;
    let mut previous = None;
    for step in 0..layout.chain_rows {
        let stage_id = u32_at(
            game_db,
            row_offset + step * layout.row_bytes + layout.stage_id_offset,
        );
        if let (Some(earlier), Some(later)) = (previous, stage_id)
            && later == earlier + 1
        {
            steps += 1;
        }
        previous = stage_id;
    }
    steps
}

/// The offset of the table's first row, or None when no chain of rows is found.
///
/// The search covers the last `search_bytes` of the section, doubling the window when no chain
/// starts there, so a table sitting at the end of the section costs only the first window. Each
/// doubling searches only the stretch it adds, so no offset is tried twice.
fn find_stage_table_start(game_db: &[u8], layout: &StageTableLayout) -> Option<i64> {
    let buffer_length = game_db.len() as i64;
    let mut searched_from = buffer_length;
    let mut window_bytes = layout.search_bytes;
    while searched_from > 0 {
        let window_start = (buffer_length - window_bytes).max(0);
        if let Some(table_start) =
            find_stage_table_start_between(game_db, layout, window_start, searched_from)
        {
            return Some(table_start);
        }
        if let Some(maximum) = layout.max_search_bytes
            && window_bytes >= maximum
        {
            return None;
        }
        searched_from = window_start;
        window_bytes *= 2;
        if let Some(maximum) = layout.max_search_bytes {
            window_bytes = window_bytes.min(maximum);
        }
    }
    None
}

fn find_stage_table_start_between(
    game_db: &[u8],
    layout: &StageTableLayout,
    first_candidate: i64,
    candidates_end: i64,
) -> Option<i64> {
    let buffer_length = game_db.len() as i64;
    let row_bytes = layout.row_bytes;
    let mut candidate = first_candidate;
    let last_candidate = candidates_end.min(buffer_length - row_bytes + 1);
    while candidate < last_candidate {
        // The zero byte rules out all but one candidate in 256 before anything else is read.
        if byte_at(game_db, candidate + layout.zero_byte_offset) == Some(0)
            && stage_row_decodes(game_db, candidate, layout, buffer_length)
            && stage_chain_starts_here(game_db, candidate, layout, buffer_length)
        {
            let chains: Vec<i64> = (candidate..(candidate + row_bytes).min(buffer_length))
                .filter(|offset| stage_chain_starts_here(game_db, *offset, layout, buffer_length))
                .collect();
            let mut table_start = *chains.iter().max_by_key(|offset| {
                (
                    stage_chain_id_steps(game_db, **offset, layout),
                    // Ties keep the earlier chain, as the reference's `max` does.
                    std::cmp::Reverse(**offset),
                )
            })?;
            while stage_row_decodes(game_db, table_start - row_bytes, layout, buffer_length) {
                table_start -= row_bytes;
            }
            return Some(table_start);
        }
        candidate += 1;
    }
    None
}

/// One stage row's id, competition and round code, in table order.
type StageRow = [Option<u32>; 3];

/// Step through the stage table from its first row, resynchronising over anything that is not
/// one. The gaps are counted because a table full of them is a table this reader is guessing
/// its way through, and that is worth reporting rather than hiding.
fn walk_stage_rows(
    game_db: &[u8],
    table_start: i64,
    layout: &StageTableLayout,
) -> (Vec<StageRow>, u64) {
    let buffer_length = game_db.len() as i64;
    let row_bytes = layout.row_bytes;
    let mut rows = Vec::new();
    let mut gaps = 0u64;
    let mut row_offset = table_start;
    while row_offset + row_bytes <= buffer_length {
        if stage_row_decodes(game_db, row_offset, layout, buffer_length) {
            rows.push([
                u32_at(game_db, row_offset + layout.stage_id_offset),
                u32_at(game_db, row_offset + layout.competition_id_offset),
                u32_at(game_db, row_offset + layout.round_offset),
            ]);
            row_offset += row_bytes;
            continue;
        }
        let furthest = (row_offset + layout.resynchronisation_bytes).min(buffer_length - row_bytes);
        let mut resynchronised = -1;
        let mut candidate = row_offset + 1;
        while candidate <= furthest {
            if byte_at(game_db, candidate + layout.zero_byte_offset) == Some(0)
                && stage_row_decodes(game_db, candidate, layout, buffer_length)
            {
                resynchronised = candidate;
                break;
            }
            candidate += 1;
        }
        if resynchronised < 0 {
            break;
        }
        gaps += 1;
        row_offset = resynchronised;
    }
    (rows, gaps)
}

/// Walk the stage table and build the lookup a fixture's competition is reached by.
///
/// A repeated stage id would merge two stages' competitions, so it is an error rather than a
/// count: whichever row came last would claim the other's fixtures.
fn read_stage_index(game_db: &[u8], layout: &StageTableLayout) -> Result<StageIndex> {
    let Some(table_start) = find_stage_table_start(game_db, layout) else {
        return Err(Error::Corrupt(
            "game_db: no stage table was found in its last stretch".into(),
        ));
    };
    let (rows, gaps) = walk_stage_rows(game_db, table_start, layout);
    let mut stage_by_id: HashMap<u32, StageInfo> = HashMap::with_capacity(rows.len());
    for [stage_id, competition_id, round_code] in rows {
        let Some(stage_id) = stage_id else {
            continue;
        };
        if stage_by_id.contains_key(&stage_id) {
            return Err(Error::Corrupt(format!(
                "game_db: stage id {stage_id} appears in two stage rows"
            )));
        }
        // The one out-of-band competition id every save carries is a marker rather than a
        // competition, so a row naming it keeps the id but no competition.
        let competition_id = competition_id.and_then(|competition_id| {
            (competition_id != MISSING_REFERENCE
                && i64::from(competition_id) < layout.competition_id_limit)
                .then_some(competition_id)
        });
        stage_by_id.insert(
            stage_id,
            StageInfo {
                competition_id,
                round_code: round_code.filter(|code| *code != MISSING_REFERENCE),
            },
        );
    }
    Ok(StageIndex { stage_by_id, gaps })
}

/// The reference names only the round codes a displayed label was matched to; every other code
/// keeps its raw number and reads as unknown rather than having a meaning carried across from a
/// neighbouring code, because a wrong name is silently wrong while a raw number is plainly
/// incomplete.
fn round_label(code: u32) -> &'static str {
    match code {
        7 => "third_round",
        8 => "fourth_round",
        16 => "quarter_final",
        17 => "semi_final",
        19 => "final",
        _ => "unknown",
    }
}

/// One match of the calendar, with every join already made.
#[derive(Debug, Clone)]
pub struct Fixture {
    pub stage_id: Option<u32>,
    pub competition_id: Option<u32>,
    /// The stored round code and the label the reference gives it, or None for a stage that
    /// names no round at all: a league matchday is a property of the match, not its stage.
    pub round: Option<(u32, &'static str)>,
    pub round_index: Option<u8>,
    pub date: Option<Date>,
    /// Minutes past midnight, so two kick-offs compare without a clock type of their own.
    pub kick_off_time: Option<u32>,
    pub season_start_year: Option<u16>,
    pub home_team_id: u32,
    pub home_club_uid: Option<u32>,
    pub home_club_name: Option<String>,
    pub home_club_short_name: Option<String>,
    pub home_team_slot: Option<u32>,
    pub away_team_id: u32,
    pub away_club_uid: Option<u32>,
    pub away_club_name: Option<String>,
    pub away_club_short_name: Option<String>,
    pub away_team_slot: Option<u32>,
    pub home_goals: Option<u8>,
    pub away_goals: Option<u8>,
    pub played: bool,
    pub is_neutral_venue: Option<bool>,
    pub stadium_uid: Option<u64>,
    pub stadium_name: Option<String>,
    pub referee_id: Option<u32>,
    pub match_rules_template: [u8; 3],
    pub date2: u32,
    pub phase: u8,
    pub leg: u8,
    pub r39_42: u32,
    pub r47_54: u64,
    /// The first unidentified byte after a stage result's score, which only a match scored from
    /// a result record carries.
    pub result_r22: Option<u8>,
}

#[cfg(test)]
impl Fixture {
    /// A match carrying only what the home-ground vote reads, so a test of that vote states three
    /// values instead of the whole calendar record.
    pub(crate) fn for_home_ground(
        club_uid: Option<u32>,
        stadium_uid: Option<u64>,
        team_slot: u32,
    ) -> Fixture {
        Fixture {
            stage_id: None,
            competition_id: None,
            round: None,
            round_index: None,
            date: None,
            kick_off_time: None,
            season_start_year: Some(2026),
            home_team_id: 1,
            home_club_uid: club_uid,
            home_club_name: None,
            home_club_short_name: None,
            home_team_slot: Some(team_slot),
            away_team_id: 2,
            away_club_uid: None,
            away_club_name: None,
            away_club_short_name: None,
            away_team_slot: None,
            home_goals: None,
            away_goals: None,
            played: false,
            is_neutral_venue: None,
            stadium_uid,
            stadium_name: None,
            referee_id: None,
            match_rules_template: [0, 0, 0],
            date2: 0,
            phase: 0,
            leg: 0,
            r39_42: 0,
            r47_54: 0,
            result_r22: None,
        }
    }
}


impl Fixture {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Fixture`.
    ///
    /// `competition_name` is null because the save stores no competition name and this reader
    /// takes no name map; the reference emits null for exactly the same reason, so the field is
    /// stated rather than left out.
    pub fn json_line(&self) -> String {
        let mut json = String::with_capacity(768);
        json::object(&mut json, |out| {
            out.optional_number("stage_id", self.stage_id.map(u64::from));
            out.optional_number("competition_id", self.competition_id.map(u64::from));
            out.null("competition_name");
            match self.round {
                Some((code, label)) => {
                    out.text("round", label);
                    out.optional_number("round_code", Some(u64::from(code)));
                }
                None => {
                    out.null("round");
                    out.null("round_code");
                }
            }
            out.optional_number("round_index", self.round_index.map(u64::from));
            out.optional_text("date", self.date.map(|date| date.to_string()).as_deref());
            out.optional_text(
                "kick_off_time",
                self.kick_off_time
                    .map(|minutes| format!("{:02}:{:02}:00", minutes / 60, minutes % 60))
                    .as_deref(),
            );
            out.optional_number(
                "season_start_year",
                self.season_start_year.map(u64::from),
            );
            out.number("home_team_id", u64::from(self.home_team_id));
            self.push_club(out, "home");
            out.number("away_team_id", u64::from(self.away_team_id));
            self.push_club(out, "away");
            out.optional_number("home_goals", self.home_goals.map(u64::from));
            out.optional_number("away_goals", self.away_goals.map(u64::from));
            out.boolean("played", self.played);
            out.optional_boolean("is_neutral_venue", self.is_neutral_venue);
            out.optional_number("stadium_uid", self.stadium_uid.map(u64::from));
            out.optional_text("stadium_name", self.stadium_name.as_deref());
            out.optional_number("referee_id", self.referee_id.map(u64::from));
            out.array("match_rules_template", self.match_rules_template, |json, value| {
                json.push_str(&value.to_string());
            });
            out.object("unknown", |out| {
                out.number("date2", u64::from(self.date2));
                out.number("phase", u64::from(self.phase));
                out.number("leg", u64::from(self.leg));
                out.number("r39_42", u64::from(self.r39_42));
                out.number("r47_54", u64::from(self.r47_54));
                out.optional_number("result_r22", self.result_r22.map(u64::from));
            });
        });
        json
    }

    /// The four fields of one side of a match, which always come from one club record.
    fn push_club(&self, out: &mut JsonObject, side: &str) {
        let (uid, name, short_name, slot) = if side == "home" {
            (
                self.home_club_uid,
                self.home_club_name.as_deref(),
                self.home_club_short_name.as_deref(),
                self.home_team_slot,
            )
        } else {
            (
                self.away_club_uid,
                self.away_club_name.as_deref(),
                self.away_club_short_name.as_deref(),
                self.away_team_slot,
            )
        };
        out.optional_number(&format!("{side}_club_uid"), uid.map(u64::from));
        out.optional_text(&format!("{side}_club_name"), name);
        out.optional_text(&format!("{side}_club_short_name"), short_name);
        out.optional_number(&format!("{side}_team_slot"), slot.map(u64::from));
    }
}


/// One kept record with the values decoding and joining it produced.
struct DecodedFixture {
    raw: RawFixture,
    date: Option<Date>,
    kick_off_time: Option<u32>,
    home_club: Option<(u32, u32)>,
    away_club: Option<(u32, u32)>,
}

/// A total order over the calendar: date, kick-off, then the two team ids.
///
/// A record whose date does not decode sorts last and one whose slot names no time sorts first
/// within its day, so neither leaves the order resting on file position.
fn sort_key(decoded: &DecodedFixture) -> (u32, u32, u32, u32) {
    (
        decoded.date.map(date_key).unwrap_or(u32::MAX),
        decoded.kick_off_time.unwrap_or(0),
        decoded.raw.home_team_id,
        decoded.raw.away_team_id,
    )
}

/// The (start, stop) index range of each run of records, in span order.
fn cluster_bounds(raw_fixtures: &[RawFixture], cluster_gap_bytes: i64) -> Vec<(usize, usize)> {
    let mut bounds = Vec::new();
    let Some(first) = raw_fixtures.first() else {
        return bounds;
    };
    let mut run_start = 0usize;
    let mut previous_offset = first.span_offset;
    for position in 1..raw_fixtures.len() {
        let span_offset = raw_fixtures[position].span_offset;
        if span_offset - previous_offset > cluster_gap_bytes {
            bounds.push((run_start, position));
            run_start = position;
        }
        previous_offset = span_offset;
    }
    bounds.push((run_start, raw_fixtures.len()));
    bounds
}

/// The span's records split into the calendar, the strays and how many runs there were.
struct SplitSpan {
    kept: Vec<RawFixture>,
    strays: Vec<RawFixture>,
    clusters: usize,
}

/// Split the records into the calendar and everything else, walking the runs once.
///
/// Records are split into runs wherever the distance between one and the next is more than the
/// layout's gap, and the run holding the most of them is the calendar. Two runs of the same
/// length leave the earlier one, so the answer never depends on which the span held first. A
/// cache can occupy bytes between calendar records without belonging to their calendar, so its
/// records are dropped before the runs vote and appear in neither part.
fn split_span(
    raw_fixtures: &[RawFixture],
    cluster_gap_bytes: i64,
    excluded_offsets: &HashSet<i64>,
) -> SplitSpan {
    let bounds = cluster_bounds(raw_fixtures, cluster_gap_bytes);
    if bounds.is_empty() {
        return SplitSpan {
            kept: Vec::new(),
            strays: Vec::new(),
            clusters: 0,
        };
    }
    if !excluded_offsets.is_empty() {
        let runs: Vec<Vec<RawFixture>> = bounds
            .iter()
            .map(|(start, stop)| {
                raw_fixtures[*start..*stop]
                    .iter()
                    .filter(|record| !excluded_offsets.contains(&record.span_offset))
                    .cloned()
                    .collect()
            })
            .filter(|run: &Vec<RawFixture>| !run.is_empty())
            .collect();
        if runs.is_empty() {
            return SplitSpan {
                kept: Vec::new(),
                strays: Vec::new(),
                clusters: 0,
            };
        }
        let clusters = runs.len();
        let mut runs = runs;
        let selected = runs
            .iter()
            .enumerate()
            .max_by_key(|(index, run)| (run.len(), std::cmp::Reverse(*index)))
            .map(|(index, _)| index)
            .unwrap_or(0);
        let kept = runs.remove(selected);
        let strays = runs.into_iter().flatten().collect();
        return SplitSpan {
            kept,
            strays,
            clusters,
        };
    }
    let selected = bounds
        .iter()
        .enumerate()
        .max_by_key(|(index, (start, stop))| (stop - start, std::cmp::Reverse(*index)))
        .map(|(index, _)| index)
        .unwrap_or(0);
    let (start, stop) = bounds[selected];
    let mut strays = Vec::with_capacity(raw_fixtures.len() - (stop - start));
    strays.extend_from_slice(&raw_fixtures[..start]);
    strays.extend_from_slice(&raw_fixtures[stop..]);
    SplitSpan {
        kept: raw_fixtures[start..stop].to_vec(),
        strays,
        clusters: bounds.len(),
    }
}

/// The ground each team used most in each season, for the pairs that played enough at home.
///
/// A pair with fewer than `minimum_fixtures` recorded grounds gets no entry, so no match of that
/// pair is called neutral on the strength of one or two records. Two grounds used equally often
/// leave the lower ordinal, so the answer never depends on record order.
fn modal_ordinals(
    ordinal_counts: &HashMap<(u32, Option<u16>), HashMap<u32, i64>>,
    minimum_fixtures: i64,
) -> HashMap<(u32, Option<u16>), u32> {
    let mut modal = HashMap::new();
    for (vote_key, counts) in ordinal_counts {
        if counts.values().sum::<i64>() < minimum_fixtures {
            continue;
        }
        let selected = counts
            .iter()
            .max_by_key(|(ordinal, count)| (**count, std::cmp::Reverse(**ordinal)))
            .map(|(ordinal, _)| *ordinal);
        if let Some(ordinal) = selected {
            modal.insert(*vote_key, ordinal);
        }
    }
    modal
}

/// How many dropped records the calendar holds no copy of, which is what the drop loses.
///
/// Most of what the filter drops repeats a match the calendar already lists, so dropping it
/// costs nothing. What is left is the fixed template block every save carries, and a few dozen
/// unplayed matches dated before the calendar begins; that remainder is a real loss, so it is
/// counted rather than dropped in silence.
fn strays_without_a_copy(kept: &[RawFixture], strays: &[RawFixture]) -> usize {
    let duplicate_key = |record: &RawFixture| {
        (
            record.home_team_id,
            record.away_team_id,
            record.packed_kick_off,
            record.kick_off_year,
        )
    };
    let kept_keys: HashSet<_> = kept.iter().map(duplicate_key).collect();
    strays
        .iter()
        .filter(|record| !kept_keys.contains(&duplicate_key(record)))
        .count()
}

/// The counts one calendar build reports: coverage, and what the cluster filter cost.
#[derive(Debug, Default)]
pub struct FixtureBuildCounts {
    pub cache_records_excluded: usize,
    pub clusters: usize,
    pub cluster_records: usize,
    pub strays_without_a_copy: usize,
    pub with_stage: usize,
    pub stage_resolved: usize,
    pub home_team_resolved: usize,
    pub away_team_resolved: usize,
    pub undated: usize,
    pub bad_kick_off_slots: usize,
    pub neutral_venue_votes: usize,
    pub with_stadium: usize,
    pub stadium_resolved: usize,
}

/// What one score join did, so a summary can say how many matches it could and could not fill.
#[derive(Debug, Default)]
pub struct ScoreCounts {
    pub accepted: usize,
    pub joined: usize,
    pub unjoined: usize,
    pub ambiguous: usize,
    pub for_unplayed: usize,
    pub disagreements: usize,
    pub summaries_used: usize,
    pub packets_used: usize,
    pub scored: usize,
}

/// What the summary locator counted, which says how much of the score coverage it carried.
#[derive(Debug, Default, Clone, Copy)]
pub struct SummaryCounts {
    pub lists_found: usize,
    pub lists_decoded: usize,
    pub records: usize,
    pub invalid_scores: usize,
}

/// What the calendar joins to, with every index already read.
struct Joins<'a> {
    stages: &'a StageIndex,
    clubs: &'a clubs::ClubIndex,
    uid_by_ordinal: &'a HashMap<u32, u64>,
    stadium_names: &'a HashMap<u32, String>,
}

/// The fields of one side of a match: all None when the team resolves to no club record, and the
/// uid and slot alone when it resolves to one the index does not hold.
fn club_fields(
    club: Option<(u32, u32)>,
    club_index: &clubs::ClubIndex,
) -> (Option<u32>, Option<String>, Option<String>, Option<u32>) {
    let Some((club_uid, team_slot)) = club else {
        return (None, None, None, None);
    };
    match club_index.club(club_uid) {
        Some(record) => (
            Some(club_uid),
            Some(record.name.clone()),
            Some(record.short_name.clone()),
            Some(team_slot),
        ),
        None => (Some(club_uid), None, None, Some(team_slot)),
    }
}

/// Decode, join and sort the calendar, keeping the physical offsets the sorted order came in.
fn build_calendar(
    span: &SpanRecords,
    layouts: &FixtureLayouts,
    joins: &Joins<'_>,
    include_referee_ids: bool,
) -> (Vec<Fixture>, Vec<i64>, FixtureBuildCounts) {
    let layout = layouts.calendar;
    let cache_offsets = &span.cache_offsets;
    let mut counts = FixtureBuildCounts::default();
    // A cache record is available to the span audit but is not a calendar anchor: it can sit
    // between calendar records without belonging to their calendar, so it votes on nothing.
    counts.cache_records_excluded = span
        .fixtures
        .iter()
        .filter(|record| cache_offsets.contains(&record.span_offset))
        .count();
    let split = split_span(&span.fixtures, layout.cluster_gap_bytes, cache_offsets);
    counts.clusters = split.clusters;
    counts.strays_without_a_copy = strays_without_a_copy(&split.kept, &split.strays);
    let mut kept = split.kept;

    // A record the strict scan could not see, framed exactly between two it did see, is
    // recovered only when both framing records are in the calendar: the framing is what proves
    // the middle record belongs here. An original anchor always wins a physical-position
    // collision, so a recovered record only ever fills a position the strict scan left empty.
    if !kept.is_empty() {
        let anchor_offsets: HashSet<i64> = kept.iter().map(|record| record.span_offset).collect();
        let mut recovered: Vec<RawFixture> = Vec::new();
        let mut seen: HashSet<i64> = HashSet::new();
        for continuation in &span.continuations {
            if !anchor_offsets.contains(&continuation.left_offset)
                || !anchor_offsets.contains(&continuation.right_offset)
            {
                continue;
            }
            for record in &continuation.fixtures {
                if continuation.left_offset < record.span_offset
                    && record.span_offset < continuation.right_offset
                    && !cache_offsets.contains(&record.span_offset)
                    && seen.insert(record.span_offset)
                {
                    recovered.push(record.clone());
                }
            }
        }
        recovered.retain(|record| !anchor_offsets.contains(&record.span_offset));
        if !recovered.is_empty() {
            kept.extend(recovered);
            kept.sort_by_key(|record| record.span_offset);
        }
    }
    counts.cluster_records = kept.len();

    // Status belongs to the preceding presence prefix. Two owned prefixes that disagree leave
    // the record's own stored status as the fallback rather than an arrival-order answer.
    let mut played_by_offset: HashMap<i64, Option<bool>> = HashMap::new();
    for presence in &span.presence {
        match played_by_offset.get(&presence.span_offset) {
            Some(existing) if *existing != Some(presence.played) => {
                played_by_offset.insert(presence.span_offset, None);
            }
            Some(_) => {}
            None => {
                played_by_offset.insert(presence.span_offset, Some(presence.played));
            }
        }
    }

    let mut decoded: Vec<DecodedFixture> = Vec::with_capacity(kept.len());
    let mut ordinal_counts: HashMap<(u32, Option<u16>), HashMap<u32, i64>> = HashMap::new();
    for raw_fixture in kept {
        let date = date_from_words(raw_fixture.packed_kick_off, raw_fixture.kick_off_year);
        if date.is_none() {
            counts.undated += 1;
        }
        let kick_off_time = kick_off_minutes(raw_fixture.packed_kick_off, layout);
        if kick_off_time.is_none() {
            counts.bad_kick_off_slots += 1;
        }
        if let Some(stage_id) = raw_fixture.stage_id {
            counts.with_stage += 1;
            if joins.stages.stage_by_id.contains_key(&stage_id) {
                counts.stage_resolved += 1;
            }
        }
        let home_club = joins
            .clubs
            .team_to_club
            .get(&raw_fixture.home_team_id)
            .copied();
        let away_club = joins
            .clubs
            .team_to_club
            .get(&raw_fixture.away_team_id)
            .copied();
        counts.home_team_resolved += usize::from(home_club.is_some());
        counts.away_team_resolved += usize::from(away_club.is_some());
        if let Some(ordinal) = raw_fixture.stadium_ordinal {
            counts.with_stadium += 1;
            if joins.uid_by_ordinal.contains_key(&ordinal) {
                counts.stadium_resolved += 1;
            }
        }
        // The vote is per team: a club's reserve and youth sides often play at grounds of their
        // own, and pooling them with the first team can outvote its stadium.
        if home_club.is_some()
            && let Some(ordinal) = raw_fixture.stadium_ordinal
        {
            *ordinal_counts
                .entry((raw_fixture.home_team_id, raw_fixture.season_start_year))
                .or_default()
                .entry(ordinal)
                .or_insert(0) += 1;
        }
        decoded.push(DecodedFixture {
            raw: raw_fixture,
            date,
            kick_off_time,
            home_club,
            away_club,
        });
    }

    let modal = modal_ordinals(&ordinal_counts, layout.neutral_venue_minimum_home_fixtures);
    counts.neutral_venue_votes = modal.len();
    // A ground one of the club's own teams usually plays at is a home ground for all of them.
    let mut club_grounds: HashMap<(u32, Option<u16>), HashSet<u32>> = HashMap::new();
    for ((team_id, season_start_year), ordinal) in &modal {
        let Some((club_uid, _slot)) = joins.clubs.team_to_club.get(team_id) else {
            continue;
        };
        club_grounds
            .entry((*club_uid, *season_start_year))
            .or_default()
            .insert(*ordinal);
    }
    decoded.sort_by_key(sort_key);

    let mut fixtures = Vec::with_capacity(decoded.len());
    let mut offsets = Vec::with_capacity(decoded.len());
    for entry in &decoded {
        let raw_fixture = &entry.raw;
        let stage = raw_fixture
            .stage_id
            .and_then(|stage_id| joins.stages.stage_by_id.get(&stage_id));
        let stadium_ordinal = raw_fixture.stadium_ordinal;
        let mut is_neutral_venue = None;
        if let (Some((home_uid, _slot)), Some(ordinal)) = (entry.home_club, stadium_ordinal) {
            let season_start_year = raw_fixture.season_start_year;
            if club_grounds
                .get(&(home_uid, season_start_year))
                .is_some_and(|grounds| grounds.contains(&ordinal))
            {
                is_neutral_venue = Some(false);
            } else if modal.contains_key(&(raw_fixture.home_team_id, season_start_year)) {
                is_neutral_venue = Some(true);
            }
        }
        let played = match played_by_offset.get(&raw_fixture.span_offset) {
            Some(Some(played)) => *played,
            _ => raw_fixture.played,
        };
        let (home_uid, home_name, home_short_name, home_slot) =
            club_fields(entry.home_club, joins.clubs);
        let (away_uid, away_name, away_short_name, away_slot) =
            club_fields(entry.away_club, joins.clubs);
        offsets.push(raw_fixture.span_offset);
        fixtures.push(Fixture {
            stage_id: raw_fixture.stage_id,
            competition_id: stage.and_then(|stage| stage.competition_id),
            round: stage
                .and_then(|stage| stage.round_code)
                .map(|code| (code, round_label(code))),
            round_index: (i64::from(raw_fixture.round_index) != layout.round_index_none_value)
                .then_some(raw_fixture.round_index),
            date: entry.date,
            kick_off_time: entry.kick_off_time,
            season_start_year: raw_fixture.season_start_year,
            home_team_id: raw_fixture.home_team_id,
            home_club_uid: home_uid,
            home_club_name: home_name,
            home_club_short_name: home_short_name,
            home_team_slot: home_slot,
            away_team_id: raw_fixture.away_team_id,
            away_club_uid: away_uid,
            away_club_name: away_name,
            away_club_short_name: away_short_name,
            away_team_slot: away_slot,
            home_goals: None,
            away_goals: None,
            played,
            is_neutral_venue,
            stadium_uid: stadium_ordinal
                .and_then(|ordinal| joins.uid_by_ordinal.get(&ordinal).copied()),
            stadium_name: stadium_ordinal
                .and_then(|ordinal| joins.stadium_names.get(&ordinal).cloned()),
            // A borrowed calendar layout reads no referee: the field is only filled where the
            // layout belongs to the build itself, which is the condition the reference gates on.
            referee_id: (played && include_referee_ids)
                .then_some(raw_fixture.referee_id)
                .flatten(),
            match_rules_template: raw_fixture.match_rules_template,
            date2: raw_fixture.date2,
            phase: raw_fixture.phase,
            leg: raw_fixture.leg,
            r39_42: raw_fixture.r39_42,
            r47_54: raw_fixture.r47_54,
            result_r22: None,
        });
    }
    (fixtures, offsets, counts)
}

/// Join the results onto the calendar, then the summaries, then the calendar's own packet
/// scores, and return the fixtures with every score the sources could vouch for.
///
/// A record that matches no fixture is dropped, and a record matching more than one fills none:
/// attributing a score by a guess is a guessed value. A fixture the calendar does not mark
/// played never receives one. The first copy of a score wins; a later copy carrying a different
/// score contradicts it and leaves the match unscored rather than letting arrival order settle
/// it, and no later source can revive it. Packets apply last so that no independent source can
/// revive a poisoned result.
fn apply_results(
    fixtures: &[Fixture],
    results: &[RawStageResult],
    summaries: &SummaryScores,
    packet_scores: &HashMap<usize, Option<ScorePair>>,
    counts: &mut ScoreCounts,
) -> Vec<Fixture> {
    let mut positions_by_key: HashMap<(u32, u32, u32), Vec<usize>> = HashMap::new();
    for (position, fixture) in fixtures.iter().enumerate() {
        let Some(date) = fixture.date else {
            continue;
        };
        positions_by_key
            .entry((date_key(date), fixture.home_team_id, fixture.away_team_id))
            .or_default()
            .push(position);
    }
    let mut scores_by_position: HashMap<usize, (u8, u8, u8)> = HashMap::new();
    let mut contradicted: HashSet<usize> = HashSet::new();
    for result in results {
        counts.accepted += 1;
        let Some(positions) =
            positions_by_key.get(&(date_key(result.date), result.home_team_id, result.away_team_id))
        else {
            counts.unjoined += 1;
            continue;
        };
        counts.joined += 1;
        if positions.len() > 1 {
            counts.ambiguous += 1;
            continue;
        }
        let position = positions[0];
        if !fixtures[position].played {
            counts.for_unplayed += 1;
            continue;
        }
        if contradicted.contains(&position) {
            continue;
        }
        match scores_by_position.get(&position) {
            None => {
                scores_by_position.insert(
                    position,
                    (result.home_goals, result.away_goals, result.r22),
                );
            }
            // The contradiction test is on the goals alone: two copies agreeing on the score
            // and differing in `r22` are not disagreeing, and the first copy's byte is kept.
            Some(written) if written.0 != result.home_goals || written.1 != result.away_goals => {
                counts.disagreements += 1;
                contradicted.insert(position);
                scores_by_position.remove(&position);
            }
            Some(_) => {}
        }
    }
    let mut scored: Vec<Fixture> = fixtures
        .iter()
        .enumerate()
        .map(|(position, fixture)| match scores_by_position.get(&position) {
            None => fixture.clone(),
            Some((home_goals, away_goals, r22)) => Fixture {
                home_goals: Some(*home_goals),
                away_goals: Some(*away_goals),
                result_r22: Some(*r22),
                ..fixture.clone()
            },
        })
        .collect();

    let mut summary_positions: HashMap<SummaryKey, Vec<usize>> = HashMap::new();
    for (position, fixture) in scored.iter().enumerate() {
        if let (Some(date), Some(competition_id)) = (fixture.date, fixture.competition_id) {
            summary_positions
                .entry((
                    date_key(date),
                    competition_id,
                    fixture.home_team_id,
                    fixture.away_team_id,
                ))
                .or_default()
                .push(position);
        }
    }
    for (key, summary_score) in &summaries.scores {
        let Some(summary_score) = summary_score else {
            continue;
        };
        let Some(positions) = summary_positions.get(key) else {
            continue;
        };
        // A summary may fill a missing complete score and nothing else: it never overwrites a
        // known one, never fills a partial one, and never revives a stage-result contradiction.
        if positions.len() != 1 {
            continue;
        }
        let position = positions[0];
        if !scored[position].played || contradicted.contains(&position) {
            continue;
        }
        if scored[position].home_goals.is_some() || scored[position].away_goals.is_some() {
            continue;
        }
        scored[position].home_goals = Some(summary_score.0);
        scored[position].away_goals = Some(summary_score.1);
        counts.summaries_used += 1;
    }
    for (position, packet_score) in packet_scores {
        let Some(packet_score) = packet_score else {
            continue;
        };
        let Some(fixture) = scored.get_mut(*position) else {
            continue;
        };
        if !fixture.played || contradicted.contains(position) {
            continue;
        }
        // A summary key two summary objects disagreed about is poisoned, and a poisoned key
        // outranks a packet score: the contradiction is evidence and the packet is not.
        if let Some(date) = fixture.date
            && let Some(competition_id) = fixture.competition_id
            && summaries
                .scores
                .get(&(
                    date_key(date),
                    competition_id,
                    fixture.home_team_id,
                    fixture.away_team_id,
                ))
                .is_some_and(Option::is_none)
        {
            continue;
        }
        if fixture.home_goals.is_some() || fixture.away_goals.is_some() {
            continue;
        }
        fixture.home_goals = Some(packet_score.0);
        fixture.away_goals = Some(packet_score.1);
        counts.packets_used += 1;
    }
    counts.scored = scored
        .iter()
        .filter(|fixture| fixture.home_goals.is_some() && fixture.away_goals.is_some())
        .count();
    scored
}

/// The fixture calendar of one save, with the score each match finished.
pub struct FixtureTable {
    pub fixtures: Vec<Fixture>,
    pub stage_rows: usize,
    pub stage_gaps: u64,
    pub fixtures_considered: u64,
    pub results_considered: u64,
    pub frame_count: usize,
    pub span_bytes: u64,
    pub stage_ms: f64,
    pub club_ms: f64,
    pub stadium_ms: f64,
    pub span_ms: f64,
    pub build_ms: f64,
    pub score_ms: f64,
    pub section_ms: f64,
    pub build_counts: FixtureBuildCounts,
    pub score_counts: ScoreCounts,
    pub summaries: SummaryCounts,
}

impl FixtureTable {
    /// Every match's JSON line, in calendar order.
    pub fn json_lines(&self) -> Vec<String> {
        self.fixtures.iter().map(Fixture::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        let counts = &self.build_counts;
        let scored = &self.score_counts;
        let dated = self.fixtures.iter().filter(|row| row.date.is_some()).count();
        let played = self.fixtures.iter().filter(|row| row.played).count();
        let total_ms = self.span_ms
            + self.stage_ms
            + self.club_ms
            + self.stadium_ms
            + self.build_ms
            + self.score_ms;
        let mut out = format!(
            "{} fixtures ({dated} dated, {played} played, {} scored) in {total_ms:.1} ms: ",
            self.fixtures.len(),
            scored.scored,
        );
        out.push_str(&format!(
            "span {:.1} ms ({} frames, {:.1} MiB, {} candidate(s)), ",
            self.span_ms,
            self.frame_count,
            self.span_bytes as f64 / (1024.0 * 1024.0),
            self.fixtures_considered,
        ));
        out.push_str(&format!(
            "stage table {:.1} ms ({} stages, {} gap(s)), club index {:.1} ms, stadium index 
             {:.1} ms, calendar {:.1} ms, scores {:.1} ms (game_db section {:.1} ms); ",
            self.stage_ms,
            self.stage_rows,
            self.stage_gaps,
            self.club_ms,
            self.stadium_ms,
            self.build_ms,
            self.score_ms,
            self.section_ms,
        ));
        out.push_str(&format!(
            "{} run(s), {} calendar row(s), {} stray(s) without a copy, {} cache record(s) 
             excluded, {} stage(s) resolved, {} home and {} away team(s) resolved, {} ground(s) 
             resolved of {}, {} undated, {} bad kick-off slot(s), {} neutral venue vote(s); ",
            counts.clusters,
            counts.cluster_records,
            counts.strays_without_a_copy,
            counts.cache_records_excluded,
            counts.stage_resolved,
            counts.home_team_resolved,
            counts.away_team_resolved,
            counts.stadium_resolved,
            counts.with_stadium,
            counts.undated,
            counts.bad_kick_off_slots,
            counts.neutral_venue_votes,
        ));
        out.push_str(&format!(
            "{} result candidate(s), {} joined, {} unjoined, {} ambiguous, {} for an unplayed 
             match, {} disagreement(s), {} from summaries, {} from packets",
            self.results_considered,
            scored.joined,
            scored.unjoined,
            scored.ambiguous,
            scored.for_unplayed,
            scored.disagreements,
            scored.summaries_used,
            scored.packets_used,
        ));
        out
    }
}

/// Read the fixture calendar of one save.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<FixtureTable> {
    Ok(read_with_clubs(container, info, None)?.0.table)
}

pub(crate) struct CalendarRead {
    pub table: FixtureTable,
    pub table_blocks: Vec<Block>,
    pub rules_blocks: Vec<RulesBlock>,
}

pub(crate) fn read_with_clubs(
    container: &Container,
    info: &SaveInfo,
    rules: Option<&RulesPreambleLayout>,
) -> Result<(CalendarRead, ClubIndex)> {
    let club_layouts = clubs::club_layouts_for(info)?;
    let stadium_layout = stadiums::stadium_layouts_for(info)?;
    let started = Instant::now();
    let game_db = container.section("game_db")?;
    let section_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let club_read = clubs::read_index(&game_db, &club_layouts)?;
    let club_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let stadium_read = stadiums::read_index(&game_db, stadium_layout)?;
    let stadium_ms = started.elapsed().as_secs_f64() * 1000.0;

    let mut read = read_with_indexes(container, info, &game_db, &club_read.index, &stadium_read, rules)?;
    read.table.section_ms = section_ms;
    read.table.club_ms = club_ms;
    read.table.stadium_ms = stadium_ms;
    Ok((read, club_read.index))
}

/// Read the span using indexes already built from the same database section.
pub(crate) fn read_with_indexes(
    container: &Container,
    info: &SaveInfo,
    game_db: &[u8],
    clubs: &ClubIndex,
    stadiums: &stadiums::GroundIndex,
    rules: Option<&RulesPreambleLayout>,
) -> Result<CalendarRead> {
    let layouts = fixture_layouts_for(info)?;
    let Some(clock) = info.game_date else {
        return Err(Error::Corrupt(format!(
            "region {SPAN_REGION:?}: the save's in-game date could not be read, so the kick-off \
             year window cannot be built"
        )));
    };
    let started = Instant::now();
    let stage_index = read_stage_index(game_db, layouts.stages)?;
    let stage_ms = started.elapsed().as_secs_f64() * 1000.0;

    let summaries = locate_match_summary_scores(game_db, layouts.summaries);

    let started = Instant::now();
    let span = scan_span(container, &layouts, clock.year, rules)?;
    let span_ms = started.elapsed().as_secs_f64() * 1000.0;

    let uid_by_ordinal = stadiums.uid_by_ordinal();
    let stadium_names = stadiums.name_by_ordinal();
    let joins = Joins {
        stages: &stage_index,
        clubs,
        uid_by_ordinal: &uid_by_ordinal,
        stadium_names: &stadium_names,
    };
    let started = Instant::now();
    let (mut fixtures, offsets, build_counts) = build_calendar(
        &span,
        &layouts,
        &joins,
        // The reference fills `referee_id` only where the calendar layout is the build's own;
        // a borrowed layout is read for its dates and ids, not for a referee it cannot vouch for.
        info.known_build,
    );
    let build_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let dates: Vec<Date> = fixtures.iter().filter_map(|fixture| fixture.date).collect();
    let (results, results_considered) = if dates.is_empty() {
        (Vec::new(), 0u64)
    } else {
        // The acceptance window is the calendar's own first and last date, so a record dated
        // outside what the calendar covers is dropped for want of somewhere to put it.
        let earliest = *dates.iter().min().expect("a non-empty list of dates");
        let latest = *dates.iter().max().expect("a non-empty list of dates");
        let mut results: Vec<RawStageResult> = span
            .results
            .iter()
            .filter(|result| result_in_scope(result, &stage_index.stage_by_id, earliest, latest))
            .cloned()
            .collect();
        let mut candidates = span.results_considered;
        // A section the save does not list is skipped rather than raising, since a save need
        // not carry every one of them.
        for name in layouts.results.regions {
            if container.entry(name).is_none() {
                continue;
            }
            let section = container.section(name)?;
            let located = locate_stage_results(
                &section,
                layouts.results,
                &stage_index.stage_by_id,
                earliest,
                latest,
            )?;
            candidates += located.candidates;
            results.extend(located.results);
        }
        (results, candidates)
    };
    // The packet scores are keyed by the sorted calendar's own physical positions, and two
    // packets that disagree about one position leave it unscored rather than letting the later
    // one win.
    let mut scores_by_offset: HashMap<i64, Option<ScorePair>> = HashMap::new();
    for raw in &span.scores {
        match scores_by_offset.get(&raw.span_offset) {
            Some(existing) if *existing != raw.goals => {
                scores_by_offset.insert(raw.span_offset, None);
            }
            Some(_) => {}
            None => {
                scores_by_offset.insert(raw.span_offset, raw.goals);
            }
        }
    }
    let packet_scores: HashMap<usize, Option<ScorePair>> = offsets
        .iter()
        .enumerate()
        .filter_map(|(position, offset)| {
            scores_by_offset
                .get(offset)
                .map(|score| (position, *score))
        })
        .collect();
    let mut score_counts = ScoreCounts::default();
    fixtures = apply_results(
        &fixtures,
        &results,
        &summaries,
        &packet_scores,
        &mut score_counts,
    );
    let score_ms = started.elapsed().as_secs_f64() * 1000.0;
    let table = FixtureTable {
        fixtures,
        stage_rows: stage_index.stage_by_id.len(),
        stage_gaps: stage_index.gaps,
        fixtures_considered: span.fixtures_considered,
        results_considered,
        frame_count: span.frame_count,
        span_bytes: span.span_bytes,
        stage_ms,
        club_ms: 0.0,
        stadium_ms: 0.0,
        span_ms,
        build_ms,
        score_ms,
        section_ms: 0.0,
        build_counts,
        score_counts,
        summaries: SummaryCounts {
            lists_found: summaries.lists_found,
            lists_decoded: summaries.lists_decoded,
            records: summaries.records,
            invalid_scores: summaries.invalid_scores,
        },
    };
    Ok(CalendarRead { table, table_blocks: span.table_blocks, rules_blocks: span.rules_blocks })
}

#[cfg(test)]
mod tests;
