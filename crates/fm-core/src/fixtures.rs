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

use crate::clubs;
use crate::container::{Container, Error, RegionBounds, Result};
use crate::info::{Date, SaveInfo};
use crate::layouts::{
    FixtureCalendarLayout, LeagueTableLayout, MatchSummaryLayout, StageResultLayout,
    StageTableLayout, fm26, fm27,
};
use crate::scan::{MISSING_REFERENCE, for_each_match};
use crate::stadiums;

/// The unnamed region of frames the fixture calendar, the league-table blocks and the result
/// records share. It carries no schema number, so its readers locate records by markers.
pub const SPAN_REGION: &str = "unlisted_after_non_pl_hist_ls";

/// How much of one window is carried into the next. A record and the counted packet before it
/// can straddle a frame boundary, and this is longer than either of them can be.
const CARRY_OVER_BYTES: usize = 65_536;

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

/// One fixture calendar record as stored, with the region-relative offset it was found at.
///
/// The kick-off date stays as the two raw words the record holds, so the streaming pass does no
/// date arithmetic, and `round_index` stays raw so the layout's no-round value still reads as
/// itself.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RawFixture {
    span_offset: i64,
    stage_id: Option<u32>,
    stadium_ordinal: Option<u32>,
    home_team_id: u32,
    away_team_id: u32,
    packed_kick_off: u16,
    kick_off_year: u16,
    season_start_year: Option<u16>,
    referee_id: Option<u32>,
    round_index: u8,
    played: bool,
    date2: u32,
    phase: u8,
    leg: u8,
    r39_42: u32,
    match_rules_template: [u8; 3],
    r47_54: u64,
}

/// Calendar rows framed exactly between two records the strict scan accepted.
#[derive(Debug, Clone)]
struct RawFixtureContinuation {
    left_offset: i64,
    right_offset: i64,
    fixtures: Vec<RawFixture>,
}

/// The result-presence prefix owned by one complete physical calendar record.
#[derive(Debug, Clone, Copy)]
struct RawFixturePresence {
    span_offset: i64,
    played: bool,
}

/// A counted packet's score for its following physical calendar record. Both goals are None
/// when the packet's score fields are not ones it can vouch for, which leaves the score to
/// another source rather than to a guess.
#[derive(Debug, Clone, Copy)]
struct RawFixtureScore {
    span_offset: i64,
    goals: Option<(u8, u8)>,
}

/// One stage-keyed result record as stored.
///
/// The date is decoded where the record is found because the locator has to decode it anyway to
/// accept the record. `r22` is the first of the five unidentified bytes after the score.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RawStageResult {
    date: Date,
    stage_id: u32,
    home_team_id: u32,
    away_team_id: u32,
    home_goals: u8,
    away_goals: u8,
    r22: u8,
}

/// What one streamed pass over the span found that this table needs.
struct SpanRecords {
    fixtures: Vec<RawFixture>,
    continuations: Vec<RawFixtureContinuation>,
    presence: Vec<RawFixturePresence>,
    scores: Vec<RawFixtureScore>,
    cache_offsets: HashSet<i64>,
    results: Vec<RawStageResult>,
    fixtures_considered: u64,
    results_considered: u64,
    frame_count: usize,
    span_bytes: u64,
}

/// Everything the strict fixture scan needs from a layout, derived once.
struct FixtureScan<'a> {
    layout: &'a FixtureCalendarLayout,
    /// The first sentinel's offset from the record start, which is where a match begins.
    match_offset: i64,
    sentinels: [(i64, u8); 2],
    /// The kick-off year's offset from the match start; the year window is matched there.
    year_offset_from_match: i64,
    lowest_year: u16,
    highest_year: u16,
    lowest_team_id: u32,
    highest_team_id: u32,
    marker_byte_value: u8,
    record_bytes: i64,
    /// The played byte: everything before it is the record's core, and the byte itself belongs
    /// to the presence prefix that precedes the next record.
    core_end: i64,
    /// How far back a window must start for a record straddling its first byte to be found.
    search_back_bytes: usize,
}

impl<'a> FixtureScan<'a> {
    fn new(layout: &'a FixtureCalendarLayout, clock_year: u16) -> Result<Self> {
        if layout.sentinel_offsets.len() != 2 {
            return Err(Error::Corrupt(
                "a fixture record is located by exactly two sentinel bytes".into(),
            ));
        }
        let mut sentinels = [
            (
                layout.sentinel_offsets[0].0,
                layout.sentinel_offsets[0].1 as u8,
            ),
            (
                layout.sentinel_offsets[1].0,
                layout.sentinel_offsets[1].1 as u8,
            ),
        ];
        sentinels.sort_unstable();
        let first_offset = sentinels[0].0;
        let second_offset = sentinels[1].0;
        let year_low_offset = layout.kick_off_date_offset + 2;
        if first_offset < 0 || second_offset <= first_offset || second_offset >= year_low_offset {
            return Err(Error::Corrupt(
                "the fixture sentinels do not sit before the kick-off year".into(),
            ));
        }
        let (lowest_team_id, highest_team_id) = layout.team_id_range;
        Ok(FixtureScan {
            layout,
            match_offset: first_offset,
            sentinels,
            year_offset_from_match: year_low_offset - first_offset,
            lowest_year: clock_year.saturating_sub(layout.years_before_clock as u16),
            highest_year: clock_year.saturating_add(layout.years_after_clock as u16),
            lowest_team_id: lowest_team_id as u32,
            highest_team_id: highest_team_id as u32,
            marker_byte_value: layout.marker_byte_value as u8,
            record_bytes: layout.record_bytes,
            core_end: layout.played_offset,
            search_back_bytes: (layout.record_bytes - layout.marker_byte_offset) as usize,
        })
    }

    fn teams_are_in_range(&self, home: u32, away: u32) -> bool {
        (self.lowest_team_id..=self.highest_team_id).contains(&home)
            && (self.lowest_team_id..=self.highest_team_id).contains(&away)
    }
}

/// One record's fields, read from `at` in the window and named by its region-relative offset.
///
/// The two are separate because a window starts part-way into the region: the bytes are indexed
/// from the carry the window begins with, while every offset a record is reported by, and every
/// cache or continuation is framed by, counts from the region's own start.
///
/// The stored values keep the reference's conventions: a ground ordinal counts from zero and is
/// absent when the stored word is zero or the missing reference, a stage or referee id is
/// absent only when it is the missing reference, and a season year of zero means "none".
fn read_record(
    buf: &[u8],
    at: i64,
    record_start: i64,
    played: bool,
    layout: &FixtureCalendarLayout,
) -> Option<RawFixture> {
    let field = |offset: i64| at + offset;
    let stored_stadium = u32_at(buf, field(layout.stadium_ordinal_offset))?;
    let stage_id = u32_at(buf, field(layout.stage_id_offset))?;
    let referee_id = u32_at(buf, field(layout.referee_id_offset))?;
    let season_start_year = u16_at(buf, field(layout.season_start_year_offset))?;
    let template = slice_at(
        buf,
        field(layout.match_rules_template_offset),
        layout.match_rules_template_bytes,
    )?;
    Some(RawFixture {
        span_offset: record_start,
        stage_id: (stage_id != MISSING_REFERENCE).then_some(stage_id),
        stadium_ordinal: (stored_stadium != 0 && stored_stadium != MISSING_REFERENCE)
            .then(|| stored_stadium - 1),
        home_team_id: u32_at(buf, field(layout.home_team_id_offset))?,
        away_team_id: u32_at(buf, field(layout.away_team_id_offset))?,
        packed_kick_off: u16_at(buf, field(layout.kick_off_date_offset))?,
        kick_off_year: u16_at(buf, field(layout.kick_off_date_offset) + 2)?,
        season_start_year: (season_start_year != 0).then_some(season_start_year),
        referee_id: (referee_id != 0 && referee_id != MISSING_REFERENCE).then_some(referee_id),
        round_index: byte_at(buf, field(layout.round_index_offset))?,
        played,
        date2: u32_at(buf, field(layout.date2_offset))?,
        phase: byte_at(buf, field(layout.phase_offset))?,
        leg: byte_at(buf, field(layout.leg_offset))?,
        r39_42: u32_at(buf, field(layout.r39_42_offset))?,
        match_rules_template: [template[0], template[1], template[2]],
        r47_54: u64_at(buf, field(layout.r47_54_offset))?,
    })
}

/// Every accepted record in one window, in file order, and how many candidates were judged.
///
/// A candidate is counted when it lies past the high-water mark, whether or not it is accepted,
/// so the count says how selective the acceptance test had to be. The mark itself is what stops
/// a record straddling a frame boundary from being read twice: a record already behind it
/// belongs to an earlier window.
fn collect_fixture_records(
    window: &[u8],
    origin: i64,
    search_from: usize,
    scan: &FixtureScan<'_>,
    considered_to: &mut i64,
    fixtures: &mut Vec<RawFixture>,
) -> u64 {
    let layout = scan.layout;
    let window_length = window.len() as i64;
    let marker_byte_offset = layout.marker_byte_offset;
    let record_bytes = scan.record_bytes;
    let mut candidates = 0u64;
    for_each_match(
        window,
        &[scan.sentinels[0].1],
        search_from,
        window.len(),
        &mut |at| {
            let record_start = at as i64 - scan.match_offset;
            if record_start + marker_byte_offset < 0 || record_start + record_bytes > window_length
            {
                return true;
            }
            // The pattern matched the sentinels and a year inside the window; they are checked
            // again because the reference checks them again, and a layout whose pattern was
            // looser than its sentinels then says so here rather than one table later.
            let Some(year) = u16_at(window, at as i64 + scan.year_offset_from_match) else {
                return true;
            };
            if !(scan.lowest_year..=scan.highest_year).contains(&year) {
                return true;
            }
            if scan
                .sentinels
                .iter()
                .any(|(offset, value)| byte_at(window, record_start + offset) != Some(*value))
            {
                return true;
            }
            let absolute = origin + record_start;
            if absolute <= *considered_to {
                return true;
            }
            *considered_to = absolute;
            candidates += 1;
            if byte_at(window, record_start + marker_byte_offset) != Some(scan.marker_byte_value) {
                return true;
            }
            let (Some(home_team_id), Some(away_team_id)) = (
                u32_at(window, record_start + layout.home_team_id_offset),
                u32_at(window, record_start + layout.away_team_id_offset),
            ) else {
                return true;
            };
            if !scan.teams_are_in_range(home_team_id, away_team_id) {
                return true;
            }
            let played = byte_at(window, record_start + layout.played_offset)
                .is_some_and(|byte| byte != 0);
            if let Some(record) = read_record(window, record_start, absolute, played, layout) {
                fixtures.push(record);
            }
            true
        },
    );
    candidates
}

/// The incremental framing of records the strict scan accepted but did not read.
///
/// Between two accepted records the save stores a presence byte and sometimes a counted packet
/// of result rows. Those bytes belong to the *following* record, so a record's own status is
/// only known once the bytes before it have been walked, and the walk has to survive a frame
/// boundary without keeping a decompressed frame alive.
struct Continuation {
    left: Option<i64>,
    cursor: i64,
    core: Option<RawFixture>,
    pending: Vec<RawFixture>,
    next_score: Option<(u8, u8)>,
    pending_scores: Vec<RawFixtureScore>,
    next_played: Option<bool>,
    pending_presence: Vec<RawFixturePresence>,
}

impl Continuation {
    const EMPTY: Continuation = Continuation {
        left: None,
        cursor: 0,
        core: None,
        pending: Vec::new(),
        next_score: None,
        pending_scores: Vec::new(),
        next_played: None,
        pending_presence: Vec::new(),
    };

    fn reset(&mut self, anchor: Option<&RawFixture>) {
        self.left = anchor.map(|anchor| anchor.span_offset);
        self.cursor = anchor.map(|anchor| anchor.span_offset).unwrap_or(0);
        self.core = anchor.cloned();
        self.pending.clear();
        self.next_score = None;
        self.pending_scores.clear();
        self.next_played = None;
        self.pending_presence.clear();
    }

    /// Advance the walk by one window, returning whether it closed exactly on `stop`.
    ///
    /// `true` means the bytes between two accepted records framed a whole calendar row and the
    /// walk stopped on the later one. `false` means it stopped short — the window ended
    /// mid-record, or the bytes did not frame a row — and the state was then reset.
    fn advance(
        &mut self,
        window: &[u8],
        origin: i64,
        scan: &FixtureScan<'_>,
        layout: &FixtureCalendarLayout,
        clock_year: u16,
        stop: Option<i64>,
    ) -> bool {
        let window_length = window.len() as i64;
        while let Some(left) = self.left {
            if self.cursor.saturating_sub(left) > layout.cluster_gap_bytes {
                self.reset(None);
                return false;
            }
            if self.core.is_none() && stop == Some(self.cursor) {
                let at = self.cursor - origin;
                if at < 0
                    || at + scan.core_end > window_length
                    || game_date(window, at + layout.kick_off_date_offset).is_none()
                {
                    self.reset(None);
                    return false;
                }
                self.keep_status(self.cursor);
                return true;
            }
            if stop.is_some_and(|stop| self.cursor >= stop) {
                self.reset(None);
                return false;
            }
            if self.core.is_some() {
                let presence_at = self.cursor + scan.core_end - origin;
                if presence_at < 0 {
                    self.reset(None);
                    return false;
                }
                if presence_at >= window_length {
                    return false;
                }
                let presence = window[presence_at as usize];
                if presence == 0 {
                    self.next_played = Some(false);
                    self.next_score = None;
                    self.cursor = origin + presence_at + 1 - layout.marker_byte_offset;
                    self.core = None;
                    continue;
                }
                if presence != 1 {
                    self.reset(None);
                    return false;
                }
                let header_at = presence_at + 1;
                if header_at + layout.secondary_header_bytes > window_length {
                    return false;
                }
                if byte_at(window, header_at) != Some(layout.secondary_marker as u8) {
                    self.reset(None);
                    return false;
                }
                let count =
                    u32_at(window, header_at + layout.secondary_count_offset).unwrap_or_default();
                self.next_played = Some(true);
                let basic = (
                    byte_at(window, header_at + layout.secondary_home_goals_offset)
                        .unwrap_or_default(),
                    byte_at(window, header_at + layout.secondary_away_goals_offset)
                        .unwrap_or_default(),
                );
                let optional = (
                    byte_at(window, header_at + layout.secondary_optional_home_goals_offset)
                        .unwrap_or_default(),
                    byte_at(window, header_at + layout.secondary_optional_away_goals_offset)
                        .unwrap_or_default(),
                );
                // The packet's score belongs to the following record, not the one just read.
                // A score the packet cannot vouch for leaves the field to another source
                // rather than ending the walk: the packet's other bytes stay unidentified.
                self.next_score = None;
                let maximum = layout.secondary_goals_maximum as u8;
                let missing = layout.secondary_missing_goals as u8;
                if basic.0.max(basic.1) <= maximum {
                    if optional == (missing, missing) {
                        self.next_score = Some(basic);
                    } else if optional.0.max(optional.1) <= maximum
                        && optional.0 >= basic.0
                        && optional.1 >= basic.1
                    {
                        self.next_score = Some(optional);
                    }
                }
                let items = layout.secondary_item_bytes * i64::from(count);
                self.cursor = origin
                    + header_at
                    + layout.secondary_header_bytes
                    + items
                    - layout.marker_byte_offset;
                self.core = None;
                continue;
            }
            let at = self.cursor - origin;
            if at + layout.marker_byte_offset < 0 {
                self.reset(None);
                return false;
            }
            // Wait for the extent the strict scan reads a record in, so a split window can
            // never consume as a provisional middle a record the strict scan still has to see.
            if at + scan.record_bytes > window_length {
                return false;
            }
            if byte_at(window, at + layout.marker_byte_offset) != Some(scan.marker_byte_value)
                || game_date(window, at + layout.kick_off_date_offset).is_none()
            {
                self.reset(None);
                return false;
            }
            let Some(played) = self.next_played else {
                self.reset(None);
                return false;
            };
            let Some(core) = read_record(window, at, self.cursor, played, layout) else {
                self.reset(None);
                return false;
            };
            self.core = Some(core.clone());
            self.keep_status(self.cursor);
            // A record the year window or the team range rejects still frames the walk: those
            // are the reference's own filters, and dropping the record here as well would
            // shift every later offset.
            let in_years = (clock_year.saturating_sub(layout.years_before_clock as u16)
                ..=clock_year.saturating_add(layout.years_after_clock as u16))
                .contains(&core.kick_off_year);
            if in_years && scan.teams_are_in_range(core.home_team_id, core.away_team_id) {
                self.pending.push(core);
            }
        }
        false
    }

    fn keep_status(&mut self, offset: i64) {
        let played = self.next_played.unwrap_or(false);
        self.pending_presence.push(RawFixturePresence {
            span_offset: offset,
            played,
        });
        if played {
            self.pending_scores.push(RawFixtureScore {
                span_offset: offset,
                goals: self.next_score,
            });
        }
    }
}

/// One counted list pair the league-table block before it owns, walked incrementally.
///
/// The bytes of a cache can sit between calendar records without belonging to the calendar, and
/// a cache record otherwise reads exactly like one, so its offsets are withheld until both of
/// its lists and the prefix after them close. Only scalar cursors survive a frame.
struct CacheState {
    cursor: i64,
    limit: i64,
    phase: CachePhase,
    list_number: u8,
    remaining: u32,
    offsets: Vec<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CachePhase {
    Vector,
    Dates,
    DateCount,
    Date,
    Count,
    Packet,
    Core,
    Next,
}

/// What one window did to a cache: either it needs the next window, or it is done and its
/// offsets are final. A rejected cache is done with nothing, and the caller drops it.
enum CacheStep {
    Pending,
    Finished(Vec<i64>),
}

impl CacheState {
    fn new(cursor: i64, limit: i64) -> Self {
        CacheState {
            cursor,
            limit,
            phase: CachePhase::Vector,
            list_number: 0,
            remaining: 0,
            offsets: Vec::new(),
        }
    }

    fn advance(
        &mut self,
        window: &[u8],
        origin: i64,
        layout: &FixtureCalendarLayout,
    ) -> CacheStep {
        let end = origin + window.len() as i64;
        // Every offset a cache record is named by sits this far after the packet that
        // introduces it: the packet ends where the next record's marker byte is, so the record
        // starts one marker's length further on.
        let record_from_packet = -layout.marker_byte_offset;
        loop {
            let needed = match self.phase {
                CachePhase::Vector => layout.cache_vector_entries_offset,
                CachePhase::Dates => layout.cache_dates_prefix.len() as i64 + 1,
                CachePhase::DateCount | CachePhase::Date | CachePhase::Count => 4,
                CachePhase::Packet => layout.secondary_header_bytes,
                CachePhase::Core => layout.cache_primary_bytes,
                CachePhase::Next => {
                    layout.cache_next_prefix.len() as i64 + layout.cache_next_header_bytes
                }
            };
            if self.cursor < origin || self.cursor + needed > self.limit {
                return CacheStep::Finished(Vec::new());
            }
            if self.cursor + needed > end {
                return CacheStep::Pending;
            }
            let at = self.cursor - origin;
            match self.phase {
                CachePhase::Vector => {
                    let Some(count) = byte_at(window, at + layout.cache_vector_count_offset)
                    else {
                        return CacheStep::Finished(Vec::new());
                    };
                    for offset in layout.cache_vector_count_copy_offsets {
                        if u16_at(window, at + offset).map(u32::from) != Some(u32::from(count)) {
                            return CacheStep::Finished(Vec::new());
                        }
                    }
                    if slice_at(
                        window,
                        at + layout.cache_vector_constant_offset,
                        layout.cache_vector_constant.len() as i64,
                    ) != Some(layout.cache_vector_constant)
                    {
                        return CacheStep::Finished(Vec::new());
                    }
                    self.cursor += layout.cache_vector_entries_offset + i64::from(count);
                    self.phase = CachePhase::Dates;
                }
                CachePhase::Dates => {
                    let prefix_end = at + layout.cache_dates_prefix.len() as i64;
                    let present = byte_at(window, prefix_end);
                    if slice_at(window, at, layout.cache_dates_prefix.len() as i64)
                        != Some(layout.cache_dates_prefix)
                        || !matches!(present, Some(0 | 1))
                    {
                        return CacheStep::Finished(Vec::new());
                    }
                    self.cursor += needed;
                    if present == Some(1) {
                        self.phase = CachePhase::DateCount;
                    } else {
                        self.cursor += layout.cache_vector_tail_bytes;
                        self.phase = CachePhase::Count;
                    }
                }
                CachePhase::DateCount => {
                    let Some(remaining) = u32_at(window, at) else {
                        return CacheStep::Finished(Vec::new());
                    };
                    self.remaining = remaining;
                    self.cursor += 4;
                    if i64::from(self.remaining) * 4 + layout.cache_vector_tail_bytes
                        > self.limit - self.cursor
                    {
                        return CacheStep::Finished(Vec::new());
                    }
                    if self.remaining != 0 {
                        self.phase = CachePhase::Date;
                    } else {
                        self.cursor += layout.cache_vector_tail_bytes;
                        self.phase = CachePhase::Count;
                    }
                }
                CachePhase::Date => {
                    if game_date(window, at).is_none() {
                        return CacheStep::Finished(Vec::new());
                    }
                    self.cursor += 4;
                    self.remaining -= 1;
                    if self.remaining == 0 {
                        self.cursor += layout.cache_vector_tail_bytes;
                        self.phase = CachePhase::Count;
                    }
                }
                CachePhase::Count => {
                    let Some(remaining) = u32_at(window, at) else {
                        return CacheStep::Finished(Vec::new());
                    };
                    self.remaining = remaining;
                    self.cursor += 4;
                    let minimum_row = layout.secondary_header_bytes + layout.cache_primary_bytes;
                    if i64::from(self.remaining) * minimum_row > self.limit - self.cursor {
                        return CacheStep::Finished(Vec::new());
                    }
                    if self.remaining != 0 {
                        self.phase = CachePhase::Packet;
                    } else if self.list_number == 0 {
                        self.list_number = 1;
                    } else {
                        self.phase = CachePhase::Next;
                    }
                }
                CachePhase::Packet => {
                    if byte_at(window, at) != Some(layout.secondary_marker as u8) {
                        return CacheStep::Finished(Vec::new());
                    }
                    let count =
                        u32_at(window, at + layout.secondary_count_offset).unwrap_or_default();
                    self.cursor +=
                        layout.secondary_header_bytes + i64::from(count) * layout.secondary_item_bytes;
                    self.phase = CachePhase::Core;
                }
                CachePhase::Core => {
                    let record = at + record_from_packet;
                    let suffix_at = record + layout.cache_primary_suffix_offset;
                    if byte_at(window, at) != Some(layout.marker_byte_value as u8)
                        || game_date(window, record + layout.kick_off_date_offset).is_none()
                        || slice_at(
                            window,
                            suffix_at,
                            layout.cache_primary_suffix.len() as i64,
                        ) != Some(layout.cache_primary_suffix)
                    {
                        return CacheStep::Finished(Vec::new());
                    }
                    self.offsets.push(self.cursor + record_from_packet);
                    self.cursor += layout.cache_primary_bytes;
                    self.remaining -= 1;
                    if self.remaining != 0 {
                        self.phase = CachePhase::Packet;
                    } else if self.list_number == 0 {
                        self.list_number = 1;
                        self.phase = CachePhase::Count;
                    } else {
                        self.phase = CachePhase::Next;
                    }
                }
                CachePhase::Next => {
                    let prefix_end = at + layout.cache_next_prefix.len() as i64;
                    if slice_at(window, at, layout.cache_next_prefix.len() as i64)
                        != Some(layout.cache_next_prefix)
                    {
                        return CacheStep::Finished(Vec::new());
                    }
                    let tag = slice_at(
                        window,
                        prefix_end + layout.cache_next_tag_offset,
                        layout.cache_next_tag_bytes,
                    )
                    .unwrap_or(&[]);
                    if tag.iter().any(|byte| !(0x20..=0x7E).contains(byte))
                        || slice_at(
                            window,
                            prefix_end + layout.cache_next_constant_offset,
                            layout.cache_next_constant.len() as i64,
                        ) != Some(layout.cache_next_constant)
                    {
                        return CacheStep::Finished(Vec::new());
                    }
                    return CacheStep::Finished(std::mem::take(&mut self.offsets));
                }
            }
        }
    }
}

/// Everything the league-table block scan needs, derived once.
struct TableScan<'a> {
    layout: &'a LeagueTableLayout,
    /// The block head's key offset, which the layout pins to the row start.
    key_offset: i64,
    /// The lowest offset the block reads, so a head before the region fails rather than wraps.
    lowest_offset: i64,
    /// The longest a block can be, which is how far back a straddling block may start.
    longest_block: i64,
}

impl<'a> TableScan<'a> {
    fn new(layout: &'a LeagueTableLayout) -> Result<Self> {
        if layout.key_offset != 0 {
            return Err(Error::Corrupt(
                "a league-table row's key must start the row, since the aggregate rows locate a \
                 block"
                    .into(),
            ));
        }
        let (_, highest_rounds) = layout.rounds_per_venue_range;
        let lowest_offset = layout.team_id_offset.min(layout.head_bytes_offset);
        Ok(TableScan {
            layout,
            key_offset: layout.key_offset,
            lowest_offset,
            longest_block: layout.matches_offset + layout.row_bytes * 2 * highest_rounds
                - lowest_offset,
        })
    }
}

/// One accepted league-table block, kept for the extent of the counted cache that follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TableBlock {
    span_offset: i64,
    rounds_per_venue: Option<u16>,
}

/// A block's aggregate rows: played, its copy, won, drawn and lost for each of the five.
fn read_aggregate_rows(
    buf: &[u8],
    head: i64,
    layout: &LeagueTableLayout,
) -> Option<Vec<[u8; 5]>> {
    let mut rows = Vec::with_capacity(layout.aggregate_count as usize);
    for step in 0..layout.aggregate_count {
        let at = head + layout.row_bytes * step;
        let mut row = [0u8; 5];
        for (position, offset) in [
            layout.played_offset,
            layout.played_copy_offset,
            layout.won_offset,
            layout.drawn_offset,
            layout.lost_offset,
        ]
        .into_iter()
        .enumerate()
        {
            row[position] = byte_at(buf, at + offset)?;
        }
        rows.push(row);
    }
    Some(rows)
}

/// Every accepted league-table block in one window, in file order.
///
/// Only each block's offset and round count are kept: the fixtures reader needs the counted
/// cache a block owns, not the league table it states, and the rows a cache may hold are read
/// from the cache itself. The acceptance rules are the reference's own, because a block it
/// rejects owns no cache, and accepting one here would let a cache's rows vote as calendar
/// records.
fn collect_table_blocks(
    window: &[u8],
    origin: i64,
    search_from: usize,
    scan: &TableScan<'_>,
    considered_to: &mut i64,
    blocks: &mut Vec<TableBlock>,
) {
    let layout = scan.layout;
    let window_length = window.len() as i64;
    let row_bytes = layout.row_bytes;
    let key = layout.unplayed_key as u32;
    let (lowest_rounds, highest_rounds) = layout.rounds_per_venue_range;
    let mut stopped = false;
    for_each_match(
        window,
        &key.to_le_bytes(),
        search_from,
        window.len(),
        &mut |at| {
            if stopped {
                return false;
            }
            let head = at as i64;
            // The pattern spans the aggregate rows: the unplayed key starts each of them.
            for step in 0..layout.aggregate_count {
                if u32_at(window, head + row_bytes * step + scan.key_offset) != Some(key) {
                    return true;
                }
            }
            if head + scan.lowest_offset < 0 {
                return true;
            }
            if head + layout.matches_offset > window_length {
                stopped = true;
                return false;
            }
            let match_rows_flag = match layout.match_rows_flag_offset {
                Some(offset) => byte_at(window, head + offset).unwrap_or_default(),
                None => 1,
            };
            let mut rounds_per_venue = None;
            let mut in_range = match_rows_flag == 0;
            let mut match_count = 0i64;
            if match_rows_flag == 1 {
                let stored =
                    u16_at(window, head + layout.rounds_per_venue_offset).unwrap_or_default();
                rounds_per_venue = Some(stored);
                in_range = (lowest_rounds..=highest_rounds).contains(&i64::from(stored));
                match_count = 2 * i64::from(stored);
            }
            let block_end = head + layout.matches_offset + row_bytes * match_count;
            if in_range && block_end > window_length {
                // Deferred rather than rejected: a block is variable length, so a later
                // candidate can still be judged where this one cannot, and judging it would
                // move the high-water mark past this head for good.
                stopped = true;
                return false;
            }
            let absolute = origin + head;
            if absolute <= *considered_to {
                return true;
            }
            *considered_to = absolute;
            if !in_range {
                return true;
            }
            let Some(rows) = read_aggregate_rows(window, head, layout) else {
                return true;
            };
            let Some(total_played) = rows.first().map(|row| i64::from(row[0])) else {
                return true;
            };
            if total_played == 0 {
                return true;
            }
            let short_is_allowed = layout.results_may_fall_short_of_played;
            if rows.iter().any(|row| {
                row[0] != row[1]
                    || i64::from(row[0]) < i64::from(row[2]) + i64::from(row[3]) + i64::from(row[4])
                    || (!short_is_allowed && row[0] != row[2] + row[3] + row[4])
            }) {
                return true;
            }
            // The five aggregate rows are total, home, away, first half and second half, and
            // the two pairs must add up to the total.
            let played = |position: usize| rows.get(position).map(|row| i64::from(row[0]));
            let (Some(home_played), Some(away_played), Some(first_half), Some(second_half)) =
                (played(1), played(2), played(3), played(4))
            else {
                return true;
            };
            if home_played + away_played != total_played
                || first_half + second_half != total_played
            {
                return true;
            }
            blocks.push(TableBlock {
                span_offset: absolute,
                rounds_per_venue,
            });
            true
        },
    );
}

/// Everything the result scan needs from a layout, derived once.
struct ResultScan<'a> {
    layout: &'a StageResultLayout,
    sentinel: [u8; 2],
    /// The zero byte's offset from the sentinel that starts a match, so no single pattern needs
    /// to span the fields between them.
    zero_offset_from_match: i64,
    lead_byte_value: u8,
}

impl<'a> ResultScan<'a> {
    fn new(layout: &'a StageResultLayout) -> Result<Self> {
        Ok(ResultScan {
            layout,
            sentinel: (layout.sentinel_value as u16).to_le_bytes(),
            zero_offset_from_match: layout.zero_byte_offset - layout.sentinel_offset,
            lead_byte_value: layout.lead_byte_value as u8,
        })
    }
}

/// Every structurally sound result record in one window, in file order, and the candidates
/// judged.
///
/// Only what a record says by itself is checked here: the span pass runs before the calendar
/// and the stage table exist, so whether a record could name a match is decided afterwards, by
/// the one predicate both this route and the sections' route are judged by.
fn collect_results(
    window: &[u8],
    origin: i64,
    search_from: usize,
    scan: &ResultScan<'_>,
    considered_to: &mut i64,
    results: &mut Vec<RawStageResult>,
) -> u64 {
    let layout = scan.layout;
    let window_length = window.len() as i64;
    let record_bytes = layout.record_bytes;
    let goals_maximum = layout.goals_maximum as u8;
    let (lowest_team_id, highest_team_id) = layout.team_id_range;
    let mut candidates = 0u64;
    for_each_match(
        window,
        &scan.sentinel,
        search_from,
        window.len(),
        &mut |at| {
            let match_start = at as i64;
            if byte_at(window, match_start + scan.zero_offset_from_match) != Some(0) {
                return true;
            }
            let record_start = match_start - layout.sentinel_offset;
            if record_start < 0 || record_start + record_bytes > window_length {
                return true;
            }
            let absolute = origin + record_start;
            if absolute <= *considered_to {
                return true;
            }
            *considered_to = absolute;
            candidates += 1;
            if byte_at(window, record_start + layout.lead_byte_offset)
                != Some(scan.lead_byte_value)
            {
                return true;
            }
            let (Some(home_team_id), Some(away_team_id)) = (
                u32_at(window, record_start + layout.home_team_id_offset),
                u32_at(window, record_start + layout.away_team_id_offset),
            ) else {
                return true;
            };
            if !(lowest_team_id..=highest_team_id).contains(&i64::from(home_team_id))
                || !(lowest_team_id..=highest_team_id).contains(&i64::from(away_team_id))
            {
                return true;
            }
            let (Some(home_goals), Some(away_goals)) = (
                byte_at(window, record_start + layout.home_goals_offset),
                byte_at(window, record_start + layout.away_goals_offset),
            ) else {
                return true;
            };
            if home_goals > goals_maximum || away_goals > goals_maximum {
                return true;
            }
            let Some(date) = game_date(window, record_start + layout.date_offset) else {
                return true;
            };
            let (Some(stage_id), Some(r22)) = (
                u32_at(window, record_start + layout.stage_id_offset),
                byte_at(window, record_start + layout.r22_offset),
            ) else {
                return true;
            };
            results.push(RawStageResult {
                date,
                stage_id,
                home_team_id,
                away_team_id,
                home_goals,
                away_goals,
                r22,
            });
            true
        },
    );
    candidates
}

/// The result records one section yielded, and the candidates the locator judged.
struct LocatedResults {
    results: Vec<RawStageResult>,
    candidates: u64,
}

/// Whether a record could name a match this calendar holds: the one acceptance rule both the
/// span's records and the sections' records are judged by.
///
/// Both tests need a reader that has already run: the stage table for the ids, and the calendar
/// for the dates it covers.
fn result_in_scope(
    result: &RawStageResult,
    stage_ids: &HashMap<u32, StageInfo>,
    earliest: Date,
    latest: Date,
) -> bool {
    earliest <= result.date && result.date <= latest && stage_ids.contains_key(&result.stage_id)
}

/// Every in-scope result record in one section's bytes.
fn locate_stage_results(
    section: &[u8],
    layout: &StageResultLayout,
    stage_ids: &HashMap<u32, StageInfo>,
    earliest: Date,
    latest: Date,
) -> Result<LocatedResults> {
    let scan = ResultScan::new(layout)?;
    let mut found = Vec::new();
    let mut considered_to = -1;
    let candidates = collect_results(section, 0, 0, &scan, &mut considered_to, &mut found);
    found.retain(|result| result_in_scope(result, stage_ids, earliest, latest));
    Ok(LocatedResults {
        results: found,
        candidates,
    })
}

/// Both goals of one match, as the sources that carry a score state them.
type ScorePair = (u8, u8);

/// The key a summary row is joined by: the date, the competition and both teams.
type SummaryKey = (u32, u32, u32, u32);

/// Scores from complete owned match summaries, and what the locator counted.
struct SummaryScores {
    scores: HashMap<SummaryKey, Option<ScorePair>>,
    lists_found: usize,
    lists_decoded: usize,
    records: usize,
    invalid_scores: usize,
}

/// Whether a summary header at `at` is structurally sound: its two uid words agree and are
/// neither zero nor the missing reference, and its trailing word holds a value a real header
/// stores.
fn summary_header_is_sound(game_db: &[u8], at: i64, layout: &MatchSummaryLayout) -> bool {
    let Some(uid) = u32_at(game_db, at + layout.uid_offset) else {
        return false;
    };
    if uid == 0
        || uid == MISSING_REFERENCE
        || u32_at(game_db, at + layout.uid_copy_offset) != Some(uid)
    {
        return false;
    }
    u32_at(game_db, at + layout.header_word_offset)
        .is_some_and(|word| layout.header_word_values.iter().any(|value| *value as u32 == word))
}

/// One summary object's rows and the offset after it, or None when its grammar does not close.
fn walk_summary_object(
    game_db: &[u8],
    at: i64,
    count: u32,
    layout: &MatchSummaryLayout,
) -> Option<(Vec<(SummaryKey, ScorePair)>, i64)> {
    let end = game_db.len() as i64;
    let mut offset = at + layout.header_bytes;
    if i64::from(count) > (end - offset) / layout.record_bytes {
        return None;
    }
    let mut rows = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if byte_at(game_db, offset + layout.lead_byte_offset) != Some(layout.lead_byte_value as u8)
        {
            return None;
        }
        let date = game_date(game_db, offset + layout.date_offset)?;
        let competition = u32_at(game_db, offset + layout.competition_id_offset)?;
        let home = u32_at(game_db, offset + layout.home_team_id_offset)?;
        let away = u32_at(game_db, offset + layout.away_team_id_offset)?;
        let score = (
            byte_at(game_db, offset + layout.home_goals_offset)?,
            byte_at(game_db, offset + layout.away_goals_offset)?,
        );
        rows.push(((date_key(date), competition, home, away), score));
        offset += layout.record_bytes;
    }
    for _ in 0..layout.trailing_array_count {
        if offset + 4 > end {
            return None;
        }
        let words = u32_at(game_db, offset)?;
        offset += 4;
        if i64::from(words) > (end - offset) / 4 {
            return None;
        }
        offset += i64::from(words) * 4;
    }
    if offset + 4 > end {
        return None;
    }
    if slice_at(game_db, offset, 4) != Some(layout.null_date_bytes)
        && game_date(game_db, offset).is_none()
    {
        return None;
    }
    Some((rows, offset + 4))
}

/// Whether the bytes a summary header states hold the values a real header holds.
///
/// The pattern the reference matches is the run from the lowest constrained offset to the
/// highest, so this checks the same run with the same classes and lets every other byte be
/// anything. The kind byte is the lowest constrained offset in every summary layout this crate
/// carries, which is why the search can scan for it alone.
fn summary_header_constraints(
    game_db: &[u8],
    at: i64,
    layout: &MatchSummaryLayout,
    first: i64,
    last: i64,
) -> bool {
    let (lowest_ability, highest_ability) = layout.ability_range;
    let (lowest_attribute, highest_attribute) = layout.attributes_range;
    for offset in first..=last {
        let Some(byte) = byte_at(game_db, at + offset) else {
            return false;
        };
        let expected = if offset == layout.kind_offset {
            byte == layout.kind_value as u8
        } else if layout.ability_offsets.contains(&offset) {
            (lowest_ability as u8..=highest_ability as u8).contains(&byte)
        } else if layout
            .ability_offsets
            .iter()
            .any(|ability| *ability + 1 == offset)
        {
            byte == 0
        } else if (layout.attributes_offset
            ..layout.attributes_offset + layout.attributes_count)
            .contains(&offset)
        {
            (lowest_attribute as u8..=highest_attribute as u8).contains(&byte)
        } else if layout.flag_offsets.contains(&offset) {
            byte <= 1
        } else {
            true
        };
        if !expected {
            return false;
        }
    }
    true
}

/// The first `needle` byte at or after `from`.
fn find_byte(buf: &[u8], needle: u8, from: usize) -> Option<usize> {
    let from = from.min(buf.len());
    buf[from..]
        .iter()
        .position(|byte| *byte == needle)
        .map(|at| from + at)
}

/// The scores every complete owned summary states.
///
/// A goal outside the layout's ceiling poisons that exact match key, as does any conflicting
/// duplicate: a key two sources disagree about is evidence that the value is not settled, so it
/// can never enrich a fixture.
fn locate_match_summary_scores(game_db: &[u8], layout: &MatchSummaryLayout) -> SummaryScores {
    let mut first = layout.kind_offset;
    let mut last = layout.kind_offset;
    for offset in layout.ability_offsets {
        first = first.min(*offset);
        last = last.max(*offset + 1);
    }
    first = first.min(layout.attributes_offset);
    last = last.max(layout.attributes_offset + layout.attributes_count - 1);
    for offset in layout.flag_offsets {
        first = first.min(*offset);
        last = last.max(*offset);
    }
    let goals_maximum = layout.goals_maximum as u8;
    let mut scores: HashMap<SummaryKey, Option<ScorePair>> = HashMap::new();
    let mut found = 0usize;
    let mut decoded = 0usize;
    let mut records = 0usize;
    let mut invalid = 0usize;
    let mut start = 0usize;
    while let Some(hit) = find_byte(game_db, layout.kind_value as u8, start) {
        start = hit + 1;
        let at = hit as i64 - first;
        if at < 0 || at + layout.header_bytes > game_db.len() as i64 {
            continue;
        }
        if !summary_header_constraints(game_db, at, layout, first, last)
            || !summary_header_is_sound(game_db, at, layout)
        {
            continue;
        }
        let Some(count) = byte_at(game_db, at + layout.count_offset) else {
            continue;
        };
        let walked = walk_summary_object(game_db, at, u32::from(count), layout);
        found += 1;
        let Some((rows, after)) = walked else {
            continue;
        };
        decoded += 1;
        records += rows.len();
        for (key, pair) in rows {
            if pair.0.max(pair.1) > goals_maximum {
                invalid += 1;
                scores.insert(key, None);
            } else {
                match scores.get(&key) {
                    None => {
                        scores.insert(key, Some(pair));
                    }
                    Some(existing) if *existing != Some(pair) => {
                        scores.insert(key, None);
                    }
                    Some(_) => {}
                }
            }
        }
        start = after as usize;
    }
    SummaryScores {
        scores,
        lists_found: found,
        lists_decoded: decoded,
        records,
        invalid_scores: invalid,
    }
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

/// One JSON object under construction, which owns its commas so a field is never separated by
/// hand and an empty object still closes.
struct JsonObject {
    out: String,
}

impl JsonObject {
    fn new() -> Self {
        let mut out = String::with_capacity(768);
        out.push('{');
        JsonObject { out }
    }

    fn key(&mut self, name: &str) {
        if !self.out.ends_with('{') {
            self.out.push(',');
        }
        self.out.push('"');
        self.out.push_str(name);
        self.out.push_str("\":");
    }

    fn number(&mut self, name: &str, value: u64) {
        self.key(name);
        self.out.push_str(&value.to_string());
    }

    fn optional_number(&mut self, name: &str, value: Option<u64>) {
        self.key(name);
        match value {
            Some(value) => self.out.push_str(&value.to_string()),
            None => self.out.push_str("null"),
        }
    }

    fn text(&mut self, name: &str, value: &str) {
        self.key(name);
        push_json_string(&mut self.out, value);
    }

    fn optional_text(&mut self, name: &str, value: Option<&str>) {
        self.key(name);
        match value {
            Some(value) => push_json_string(&mut self.out, value),
            None => self.out.push_str("null"),
        }
    }

    fn boolean(&mut self, name: &str, value: bool) {
        self.key(name);
        self.out.push_str(if value { "true" } else { "false" });
    }

    fn optional_boolean(&mut self, name: &str, value: Option<bool>) {
        self.key(name);
        match value {
            Some(value) => self.out.push_str(if value { "true" } else { "false" }),
            None => self.out.push_str("null"),
        }
    }

    fn null(&mut self, name: &str) {
        self.key(name);
        self.out.push_str("null");
    }
}

impl Fixture {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Fixture`.
    ///
    /// `competition_name` is null because the save stores no competition name and this reader
    /// takes no name map; the reference emits null for exactly the same reason, so the field is
    /// stated rather than left out.
    pub fn json_line(&self) -> String {
        let mut out = JsonObject::new();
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
        self.push_club(&mut out, "home");
        out.number("away_team_id", u64::from(self.away_team_id));
        self.push_club(&mut out, "away");
        out.optional_number("home_goals", self.home_goals.map(u64::from));
        out.optional_number("away_goals", self.away_goals.map(u64::from));
        out.boolean("played", self.played);
        out.optional_boolean("is_neutral_venue", self.is_neutral_venue);
        out.optional_number("stadium_uid", self.stadium_uid.map(u64::from));
        out.optional_text("stadium_name", self.stadium_name.as_deref());
        out.optional_number("referee_id", self.referee_id.map(u64::from));
        out.key("match_rules_template");
        out.out.push('[');
        out.out.push_str(&self.match_rules_template[0].to_string());
        out.out.push(',');
        out.out.push_str(&self.match_rules_template[1].to_string());
        out.out.push(',');
        out.out.push_str(&self.match_rules_template[2].to_string());
        out.out.push(']');
        out.key("unknown");
        out.out.push('{');
        let mut unknown = out.out;
        unknown.push_str(&format!(
            "\"date2\":{},\"phase\":{},\"leg\":{},\"r39_42\":{},\"r47_54\":{},\"result_r22\":",
            self.date2, self.phase, self.leg, self.r39_42, self.r47_54
        ));
        match self.result_r22 {
            Some(value) => unknown.push_str(&value.to_string()),
            None => unknown.push_str("null"),
        }
        unknown.push_str("}}");
        unknown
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

fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character if (character as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => out.push(character),
        }
    }
    out.push('"');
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
    let layouts = fixture_layouts_for(info)?;
    let club_layouts = clubs::club_layouts_for(info)?;
    let stadium_layout = stadiums::stadium_layouts_for(info)?;
    let Some(clock) = info.game_date else {
        return Err(Error::Corrupt(format!(
            "region {SPAN_REGION:?}: the save's in-game date could not be read, so the kick-off \
             year window cannot be built"
        )));
    };
    let started = Instant::now();
    let game_db = container.section("game_db")?;
    let section_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let stage_index = read_stage_index(&game_db, layouts.stages)?;
    let stage_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let club_read = clubs::read_index(&game_db, &club_layouts)?;
    let club_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let stadium_read = stadiums::read_index(&game_db, stadium_layout)?;
    let stadium_ms = started.elapsed().as_secs_f64() * 1000.0;

    let summaries = locate_match_summary_scores(&game_db, layouts.summaries);

    let started = Instant::now();
    let span = scan_span(container, &layouts, clock.year)?;
    let span_ms = started.elapsed().as_secs_f64() * 1000.0;

    let uid_by_ordinal = stadium_read.uid_by_ordinal();
    let stadium_names = stadium_read.name_by_ordinal();
    let joins = Joins {
        stages: &stage_index,
        clubs: &club_read.index,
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
    Ok(FixtureTable {
        fixtures,
        stage_rows: stage_index.stage_by_id.len(),
        stage_gaps: stage_index.gaps,
        fixtures_considered: span.fixtures_considered,
        results_considered,
        frame_count: span.frame_count,
        span_bytes: span.span_bytes,
        stage_ms,
        club_ms,
        stadium_ms,
        span_ms,
        build_ms,
        score_ms,
        section_ms,
        build_counts,
        score_counts,
        summaries: SummaryCounts {
            lists_found: summaries.lists_found,
            lists_decoded: summaries.lists_decoded,
            records: summaries.records,
            invalid_scores: summaries.invalid_scores,
        },
    })
}

/// One streamed pass over the span's frames, keeping only what the calendar needs.
fn scan_span(
    container: &Container,
    layouts: &FixtureLayouts,
    clock_year: u16,
) -> Result<SpanRecords> {
    let mut state = SpanState {
        scan: FixtureScan::new(layouts.calendar, clock_year)?,
        table_scan: TableScan::new(layouts.tables)?,
        result_scan: ResultScan::new(layouts.results)?,
        layout: layouts.calendar,
        clock_year,
        continuation: Continuation::EMPTY,
        cache_states: Vec::new(),
        records: SpanRecords {
            fixtures: Vec::new(),
            continuations: Vec::new(),
            presence: Vec::new(),
            scores: Vec::new(),
            cache_offsets: HashSet::new(),
            results: Vec::new(),
            fixtures_considered: 0,
            results_considered: 0,
            frame_count: 0,
            span_bytes: 0,
        },
        carry: Vec::new(),
        window_origin: 0,
        tables_considered_to: -1,
        fixtures_considered_to: -1,
        results_considered_to: -1,
    };
    for frame in container.region_frames(SPAN_REGION, RegionBounds::default())? {
        state.push_frame(&frame?);
    }
    Ok(state.records)
}

/// The streaming state of one span pass: the carry between windows and every high-water mark.
///
/// Four scans share one pass because each of them reads the same frames and only one of them
/// needs a buffered region. What survives a window is scalar: the carry, one high-water mark per
/// scan, the continuation's cursors and the caches that have not closed yet.
struct SpanState<'a> {
    scan: FixtureScan<'a>,
    table_scan: TableScan<'a>,
    result_scan: ResultScan<'a>,
    layout: &'a FixtureCalendarLayout,
    clock_year: u16,
    continuation: Continuation,
    cache_states: Vec<CacheState>,
    records: SpanRecords,
    carry: Vec<u8>,
    window_origin: i64,
    tables_considered_to: i64,
    fixtures_considered_to: i64,
    results_considered_to: i64,
}

impl SpanState<'_> {
    /// Scan one window: the carry of the frames before it plus this frame.
    fn push_frame(&mut self, frame: &[u8]) {
        let mut window = Vec::with_capacity(self.carry.len() + frame.len());
        window.extend_from_slice(&self.carry);
        window.extend_from_slice(frame);
        let carry_length = self.carry.len();
        let origin = self.window_origin;
        self.records.frame_count += 1;
        self.records.span_bytes += frame.len() as u64;

        let first_new_fixture = self.records.fixtures.len();
        self.records.fixtures_considered += collect_fixture_records(
            &window,
            origin,
            carry_length.saturating_sub(self.scan.search_back_bytes),
            &self.scan,
            &mut self.fixtures_considered_to,
            &mut self.records.fixtures,
        );
        let anchors: Vec<RawFixture> = self.records.fixtures[first_new_fixture..].to_vec();
        for anchor in &anchors {
            let closed = self.continuation.advance(
                &window,
                origin,
                &self.scan,
                self.layout,
                self.clock_year,
                Some(anchor.span_offset),
            );
            if closed && !self.continuation.pending.is_empty() {
                self.records
                    .continuations
                    .push(RawFixtureContinuation {
                        left_offset: self.continuation.left.unwrap_or_default(),
                        right_offset: anchor.span_offset,
                        fixtures: std::mem::take(&mut self.continuation.pending),
                    });
            }
            if closed {
                self.records
                    .scores
                    .append(&mut self.continuation.pending_scores);
                self.records
                    .presence
                    .append(&mut self.continuation.pending_presence);
            }
            // The walk resumes from this anchor, so the record just read is what it frames
            // the next stretch from.
            self.continuation.reset(Some(anchor));
        }
        // Advance on every frame, including frames without a new anchor: only scalar cursors
        // and provisional records survive the next frame.
        self.continuation.advance(
            &window,
            origin,
            &self.scan,
            self.layout,
            self.clock_year,
            None,
        );

        let mut blocks = Vec::new();
        collect_table_blocks(
            &window,
            origin,
            carry_length.saturating_sub(self.table_scan.longest_block.max(0) as usize),
            &self.table_scan,
            &mut self.tables_considered_to,
            &mut blocks,
        );
        for block in blocks {
            let Some(rounds) = block.rounds_per_venue else {
                // A block without match rows has no known end for a cache to follow.
                continue;
            };
            let block_end = block.span_offset
                + self.table_scan.layout.matches_offset
                + self.table_scan.layout.row_bytes * 2 * i64::from(rounds);
            self.cache_states.push(CacheState::new(
                block_end,
                block_end + self.layout.cluster_gap_bytes,
            ));
        }
        let mut pending = Vec::new();
        for mut cache in self.cache_states.drain(..) {
            match cache.advance(&window, origin, self.layout) {
                CacheStep::Pending => pending.push(cache),
                CacheStep::Finished(offsets) => {
                    self.records.cache_offsets.extend(offsets);
                }
            }
        }
        self.cache_states = pending;

        self.records.results_considered += collect_results(
            &window,
            origin,
            carry_length.saturating_sub(self.result_scan.layout.record_bytes as usize),
            &self.result_scan,
            &mut self.results_considered_to,
            &mut self.records.results,
        );

        let window_end = origin + window.len() as i64;
        if window.len() > CARRY_OVER_BYTES {
            self.carry.clear();
            self.carry
                .extend_from_slice(&window[window.len() - CARRY_OVER_BYTES..]);
        } else {
            self.carry = window;
        }
        self.window_origin = window_end - self.carry.len() as i64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> &'static FixtureCalendarLayout {
        &fm27::FIXTURE_CALENDAR
    }

    fn scan() -> FixtureScan<'static> {
        FixtureScan::new(layout(), 2028).expect("the layout describes two sentinels")
    }

    /// Writes fields at record-relative offsets, so a test states a record the way the layout
    /// describes it rather than counting bytes by hand.
    struct Record {
        buf: Vec<u8>,
        at: i64,
    }

    impl Record {
        fn new() -> Self {
            // Long enough for an anchor, its presence byte and a following record at 82.
            Record {
                buf: vec![0u8; 320],
                at: 16,
            }
        }

        fn at(mut self, at: i64) -> Self {
            self.at = at;
            self
        }

        fn u8(mut self, offset: i64, value: u8) -> Self {
            self.buf[(self.at + offset) as usize] = value;
            self
        }

        fn u16(mut self, offset: i64, value: u16) -> Self {
            let at = (self.at + offset) as usize;
            self.buf[at..at + 2].copy_from_slice(&value.to_le_bytes());
            self
        }

        fn u32(mut self, offset: i64, value: u32) -> Self {
            let at = (self.at + offset) as usize;
            self.buf[at..at + 4].copy_from_slice(&value.to_le_bytes());
            self
        }

        fn bytes(mut self, offset: i64, value: &[u8]) -> Self {
            let at = (self.at + offset) as usize;
            self.buf[at..at + value.len()].copy_from_slice(value);
            self
        }

        /// The bytes every accepted record needs: the marker, both sentinels, the kick-off date
        /// and both team ids.
        fn accepted(self, year: u16) -> Self {
            let first_sentinel_offset = layout().sentinel_offsets[0].0;
            let second_sentinel_offset = layout().sentinel_offsets[1].0;
            let first_value = layout().sentinel_offsets[0].1 as u8;
            let second_value = layout().sentinel_offsets[1].1 as u8;
            self.u8(layout().marker_byte_offset, layout().marker_byte_value as u8)
                .u8(first_sentinel_offset, first_value)
                .u8(second_sentinel_offset, second_value)
                .u16(layout().kick_off_date_offset, 1)
                .u16(layout().kick_off_date_offset + 2, year)
                .u32(layout().home_team_id_offset, 41_100)
                .u32(layout().away_team_id_offset, 41_245)
                .u8(layout().played_offset, 1)
        }
    }

    fn raw_at(span_offset: i64) -> RawFixture {
        RawFixture {
            span_offset,
            stage_id: Some(1),
            stadium_ordinal: None,
            home_team_id: 10,
            away_team_id: 20,
            packed_kick_off: 1,
            kick_off_year: 2027,
            season_start_year: Some(2026),
            referee_id: None,
            round_index: 0,
            played: true,
            date2: 0,
            phase: 0,
            leg: 0,
            r39_42: 0,
            match_rules_template: [1, 56, 0],
            r47_54: 0,
        }
    }

    #[test]
    fn a_record_reads_its_stored_fields() {
        let record = Record::new()
            .accepted(2027)
            .u32(layout().stage_id_offset, MISSING_REFERENCE)
            .u32(layout().stadium_ordinal_offset, 5)
            .u16(layout().season_start_year_offset, 0)
            .u32(layout().referee_id_offset, 0)
            .bytes(layout().match_rules_template_offset, b"\x01\x38\x00");
        let raw = read_record(&record.buf, record.at, record.at, true, layout()).expect("fits");
        // A stored ground ordinal is one above the table ordinal a fixture joins through.
        assert_eq!(raw.stadium_ordinal, Some(4));
        assert_eq!(raw.stage_id, None);
        assert_eq!(raw.season_start_year, None);
        assert_eq!(raw.referee_id, None);
        assert_eq!(raw.match_rules_template, [1, 56, 0]);
        // A stored zero ground ordinal names no ground.
        let zero = Record::new()
            .accepted(2027)
            .u32(layout().stadium_ordinal_offset, 0);
        assert_eq!(
            read_record(&zero.buf, zero.at, zero.at, true, layout())
                .expect("fits")
                .stadium_ordinal,
            None
        );
    }

    #[test]
    fn the_strict_scan_accepts_only_a_record_inside_the_year_window() {
        let scan = scan();
        let record = Record::new().accepted(2027);
        let mut considered = -1;
        let mut fixtures = Vec::new();
        let candidates =
            collect_fixture_records(&record.buf, 0, 0, &scan, &mut considered, &mut fixtures);
        assert_eq!(candidates, 1);
        assert_eq!(fixtures.len(), 1);
        assert_eq!(fixtures[0].span_offset, record.at);
        // The same window again finds nothing: the record now sits behind the high-water mark.
        collect_fixture_records(&record.buf, 0, 0, &scan, &mut considered, &mut fixtures);
        assert_eq!(fixtures.len(), 1);
        // A record dated before the clock's window is not a candidate at all.
        let old = Record::new().accepted(2019);
        let mut considered = -1;
        let mut fixtures = Vec::new();
        assert_eq!(
            collect_fixture_records(&old.buf, 0, 0, &scan, &mut considered, &mut fixtures),
            0
        );
        assert!(fixtures.is_empty());
    }

    #[test]
    fn a_presence_byte_states_whether_the_next_record_was_played() {
        let scan = scan();
        let anchor = Record::new().accepted(2027);
        let anchor_raw = read_record(&anchor.buf, anchor.at, anchor.at, false, layout())
            .expect("the anchor fits");
        // A zero presence byte after the anchor's core states that the *following* record was
        // not played, whatever that record stores itself.
        let following_at = anchor.at + scan.core_end + 1 - layout().marker_byte_offset;
        let following = Record::new()
            .at(following_at)
            .accepted(2027);
        let mut buf = following.buf;
        let presence_at = (anchor.at + scan.core_end) as usize;
        buf[..presence_at].copy_from_slice(&anchor.buf[..presence_at]);
        buf[presence_at] = 0;
        let mut continuation = Continuation::EMPTY;
        continuation.reset(Some(&anchor_raw));
        let closed = continuation.advance(
            &buf,
            0,
            &scan,
            layout(),
            2028,
            Some(following_at),
        );
        assert!(closed);
        assert!(continuation.pending.is_empty(), "no middle record was framed");
        assert_eq!(continuation.pending_presence.len(), 1);
        assert!(!continuation.pending_presence[0].played);
        assert!(continuation.pending_scores.is_empty());
    }

    #[test]
    fn a_counted_packet_scores_the_record_after_it() {
        let scan = scan();
        let anchor = Record::new().accepted(2027);
        let anchor_raw = read_record(&anchor.buf, anchor.at, anchor.at, false, layout())
            .expect("the anchor fits");
        let presence_at = anchor.at + scan.core_end;
        let header_at = presence_at + 1;
        let following_at = header_at + layout().secondary_header_bytes - layout().marker_byte_offset;
        let following = Record::new().at(following_at).accepted(2027);
        let mut buf = following.buf;
        buf[..presence_at as usize].copy_from_slice(&anchor.buf[..presence_at as usize]);
        buf[presence_at as usize] = 1;
        buf[header_at as usize] = layout().secondary_marker as u8;
        // A count of zero event rows, a basic score of 2-1 and the "no optional score" pair.
        buf[(header_at + layout().secondary_home_goals_offset) as usize] = 2;
        buf[(header_at + layout().secondary_away_goals_offset) as usize] = 1;
        buf[(header_at + layout().secondary_optional_home_goals_offset) as usize] =
            layout().secondary_missing_goals as u8;
        buf[(header_at + layout().secondary_optional_away_goals_offset) as usize] =
            layout().secondary_missing_goals as u8;
        let mut continuation = Continuation::EMPTY;
        continuation.reset(Some(&anchor_raw));
        let closed = continuation.advance(&buf, 0, &scan, layout(), 2028, Some(following_at));
        assert!(closed);
        assert_eq!(continuation.pending_presence.len(), 1);
        assert!(continuation.pending_presence[0].played);
        assert_eq!(continuation.pending_scores.len(), 1);
        assert_eq!(continuation.pending_scores[0].goals, Some((2, 1)));
    }

    #[test]
    fn the_calendar_keeps_the_largest_run_and_counts_the_rest() {
        let fixtures: Vec<RawFixture> = [0, 10, 20, 1000, 1010, 2000]
            .into_iter()
            .map(raw_at)
            .collect();
        let bounds = cluster_bounds(&fixtures, 100);
        assert_eq!(bounds, vec![(0, 3), (3, 5), (5, 6)]);
        let split = split_span(&fixtures, 100, &HashSet::new());
        assert_eq!(split.clusters, 3);
        assert_eq!(split.kept.len(), 3);
        assert_eq!(split.strays.len(), 3);
        // Two runs of the same length leave the earlier one, so record order never decides.
        let tied: Vec<RawFixture> = [0, 10, 1000, 1010].into_iter().map(raw_at).collect();
        let split = split_span(&tied, 100, &HashSet::new());
        assert_eq!(
            split.kept.iter().map(|r| r.span_offset).collect::<Vec<_>>(),
            vec![0, 10]
        );
        // A cache record between calendar records belongs to neither and does not vote.
        let excluded: HashSet<i64> = [10].into_iter().collect();
        let split = split_span(&tied, 100, &excluded);
        assert_eq!(split.clusters, 2);
        assert_eq!(
            split.kept.iter().map(|r| r.span_offset).collect::<Vec<_>>(),
            vec![1000, 1010]
        );
        assert_eq!(split.strays.len(), 1);
        assert_eq!(split.strays[0].span_offset, 0);
    }

    #[test]
    fn a_dropped_record_that_repeats_a_kept_one_costs_nothing() {
        let mut kept = raw_at(0);
        kept.home_team_id = 1;
        kept.away_team_id = 2;
        kept.packed_kick_off = 5;
        kept.kick_off_year = 2027;
        let mut copy = kept.clone();
        copy.span_offset = 100;
        let mut other = kept.clone();
        other.span_offset = 200;
        other.away_team_id = 3;
        assert_eq!(
            strays_without_a_copy(&[kept], &[copy, other]),
            1
        );
    }

    #[test]
    fn a_ground_vote_needs_its_minimum_and_ties_go_to_the_lower_ordinal() {
        let mut counts: HashMap<(u32, Option<u16>), HashMap<u32, i64>> = HashMap::new();
        counts.insert((1, Some(2026)), [(3, 2), (5, 2)].into_iter().collect());
        counts.insert((2, Some(2026)), [(4, 1)].into_iter().collect());
        let modal = modal_ordinals(&counts, 5);
        assert!(modal.is_empty(), "below the minimum, no ground is a home ground");
        let modal = modal_ordinals(&counts, 2);
        assert_eq!(modal.get(&(1, Some(2026))), Some(&3));
        assert_eq!(modal.get(&(2, Some(2026))), None);
    }

    #[test]
    fn the_sort_puts_undated_last_and_no_time_first() {
        let dated = DecodedFixture {
            raw: raw_at(0),
            date: Some(Date {
                year: 2027,
                month: 1,
                day: 1,
            }),
            kick_off_time: Some(0),
            home_club: None,
            away_club: None,
        };
        let later = DecodedFixture {
            kick_off_time: Some(60),
            ..DecodedFixture {
                raw: raw_at(0),
                date: dated.date,
                kick_off_time: None,
                home_club: None,
                away_club: None,
            }
        };
        let undated = DecodedFixture {
            raw: raw_at(0),
            date: None,
            kick_off_time: None,
            home_club: None,
            away_club: None,
        };
        assert!(sort_key(&dated) < sort_key(&later));
        assert!(sort_key(&later) < sort_key(&undated));
    }

    #[test]
    fn a_kick_off_slot_past_midnight_names_no_time() {
        // Day one at slot zero is the first slot after midnight.
        assert_eq!(kick_off_minutes(1, layout()), Some(345));
        // The slot whose minutes reach a whole day names no time of day.
        let past_midnight = ((MINUTES_PER_DAY / layout().kick_off_slot_minutes
            - layout().kick_off_slot_offset) as u16)
            << TIME_SLOT_SHIFT;
        assert_eq!(kick_off_minutes(past_midnight, layout()), None);
    }

    #[test]
    fn game_dates_decode_the_stored_day_of_the_year() {
        assert_eq!(
            date_from_words(1, 2027),
            Some(Date {
                year: 2027,
                month: 1,
                day: 1
            })
        );
        // Day 60 of a leap year is the 29th of February.
        assert_eq!(
            date_from_words(60, 2028),
            Some(Date {
                year: 2028,
                month: 2,
                day: 29
            })
        );
        assert_eq!(date_from_words(0, 2027), None);
        assert_eq!(date_from_words(1, 1900), None);
        assert_eq!(date_from_words(366, 2027), None);
    }

    #[test]
    fn round_labels_name_only_the_codes_the_reference_names() {
        assert_eq!(round_label(7), "third_round");
        assert_eq!(round_label(16), "quarter_final");
        assert_eq!(round_label(19), "final");
        assert_eq!(round_label(3), "unknown");
    }

    fn result_record(home_goals: u8, away_goals: u8) -> Vec<u8> {
        let layout = &fm27::STAGE_RESULTS;
        let mut buf = vec![0u8; 64];
        let at = 4i64;
        let put_u8 = |buf: &mut Vec<u8>, offset: i64, value: u8| {
            buf[(at + offset) as usize] = value;
        };
        put_u8(&mut buf, layout.lead_byte_offset, layout.lead_byte_value as u8);
        put_u8(&mut buf, layout.home_goals_offset, home_goals);
        put_u8(&mut buf, layout.away_goals_offset, away_goals);
        put_u8(&mut buf, layout.r22_offset, 9);
        let at_index = |buf: &mut Vec<u8>, offset: i64, bytes: [u8; 4]| {
            let start = (at + offset) as usize;
            buf[start..start + 4].copy_from_slice(&bytes);
        };
        let date = [1u8, 0, 0xEB, 0x07]; // day one of 2027
        at_index(&mut buf, layout.date_offset, date);
        at_index(&mut buf, layout.stage_id_offset, 265u32.to_le_bytes());
        at_index(&mut buf, layout.home_team_id_offset, 41_100u32.to_le_bytes());
        at_index(&mut buf, layout.away_team_id_offset, 41_245u32.to_le_bytes());
        let sentinel = (layout.sentinel_value as u16).to_le_bytes();
        buf[(at + layout.sentinel_offset) as usize] = sentinel[0];
        buf[(at + layout.sentinel_offset + 1) as usize] = sentinel[1];
        buf[(at + layout.zero_byte_offset) as usize] = 0;
        buf
    }

    #[test]
    fn a_result_record_needs_its_lead_byte_and_a_goal_within_the_ceiling() {
        let layout = &fm27::STAGE_RESULTS;
        let scan = ResultScan::new(layout).expect("the sentinel fits a u16");
        let mut results = Vec::new();
        let mut considered = -1;
        let candidates =
            collect_results(&result_record(2, 1), 0, 0, &scan, &mut considered, &mut results);
        assert_eq!(candidates, 1);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].home_goals, 2);
        assert_eq!(results[0].stage_id, 265);
        assert_eq!(results[0].r22, 9);
        assert_eq!(
            results[0].date,
            Date {
                year: 2027,
                month: 1,
                day: 1
            }
        );
        let mut results = Vec::new();
        let mut considered = -1;
        assert_eq!(
            collect_results(
                &result_record(layout.goals_maximum as u8 + 1, 0),
                0,
                0,
                &scan,
                &mut considered,
                &mut results
            ),
            1,
            "the candidate is judged, and turned away"
        );
        assert!(results.is_empty());
    }

    #[test]
    fn a_result_counts_only_inside_the_calendar_and_the_stage_table() {
        let result = RawStageResult {
            date: Date {
                year: 2027,
                month: 3,
                day: 1,
            },
            stage_id: 265,
            home_team_id: 1,
            away_team_id: 2,
            home_goals: 0,
            away_goals: 0,
            r22: 0,
        };
        let stages: HashMap<u32, StageInfo> = [(265, StageInfo {
            competition_id: Some(1),
            round_code: None,
        })]
        .into_iter()
        .collect();
        let (earliest, latest) = (
            Date {
                year: 2027,
                month: 1,
                day: 1,
            },
            Date {
                year: 2027,
                month: 12,
                day: 31,
            },
        );
        assert!(result_in_scope(&result, &stages, earliest, latest));
        let other_stage: HashMap<u32, StageInfo> = HashMap::new();
        assert!(!result_in_scope(&result, &other_stage, earliest, latest));
        let late = Date {
            year: 2028,
            month: 1,
            day: 1,
        };
        assert!(!result_in_scope(&result, &stages, late, latest));
    }

    fn fixture_for_tests(home: u32, away: u32, played: bool) -> Fixture {
        Fixture {
            stage_id: Some(265),
            competition_id: Some(6_980),
            date: Some(Date {
                year: 2027,
                month: 1,
                day: 1,
            }),
            home_team_id: home,
            away_team_id: away,
            played,
            match_rules_template: [1, 56, 0],
            ..Fixture::for_home_ground(None, None, 0)
        }
    }

    fn raw_result(home: u32, away: u32, home_goals: u8, away_goals: u8) -> RawStageResult {
        RawStageResult {
            date: Date {
                year: 2027,
                month: 1,
                day: 1,
            },
            stage_id: 265,
            home_team_id: home,
            away_team_id: away,
            home_goals,
            away_goals,
            r22: 7,
        }
    }

    fn no_summaries() -> SummaryScores {
        SummaryScores {
            scores: HashMap::new(),
            lists_found: 0,
            lists_decoded: 0,
            records: 0,
            invalid_scores: 0,
        }
    }

    #[test]
    fn a_contradicted_score_is_dropped_and_an_ambiguous_key_is_never_scored() {
        let fixtures = vec![
            fixture_for_tests(1, 2, true),
            fixture_for_tests(3, 4, true),
            fixture_for_tests(5, 6, false),
        ];
        let results = vec![
            raw_result(1, 2, 1, 0),
            // A second copy that disagrees leaves the match unscored rather than letting the
            // first or the second arrival settle it.
            raw_result(1, 2, 2, 0),
            raw_result(3, 4, 1, 1),
            // A match the calendar does not mark played never receives a score.
            raw_result(5, 6, 1, 1),
        ];
        let mut counts = ScoreCounts::default();
        let scored = apply_results(
            &fixtures,
            &results,
            &no_summaries(),
            &HashMap::new(),
            &mut counts,
        );
        assert_eq!(scored[0].home_goals, None);
        assert_eq!(scored[1].home_goals, Some(1));
        assert_eq!(scored[1].result_r22, Some(7));
        assert_eq!(scored[2].home_goals, None);
        assert_eq!(counts.disagreements, 1);
        assert_eq!(counts.for_unplayed, 1);

        // The same key twice in the calendar makes the join ambiguous, so neither is scored.
        let fixtures = vec![fixture_for_tests(1, 2, true), fixture_for_tests(1, 2, true)];
        let mut counts = ScoreCounts::default();
        let scored = apply_results(
            &fixtures,
            &[raw_result(1, 2, 1, 0)],
            &no_summaries(),
            &HashMap::new(),
            &mut counts,
        );
        assert_eq!(scored[0].home_goals, None);
        assert_eq!(scored[1].home_goals, None);
        assert_eq!(counts.ambiguous, 1);
    }

    #[test]
    fn a_summary_fills_only_a_missing_score_and_a_poisoned_key_outranks_a_packet() {
        let key = (
            date_key(Date {
                year: 2027,
                month: 1,
                day: 1,
            }),
            6_980,
            1,
            2,
        );
        let mut summaries = no_summaries();
        summaries.scores.insert(key, Some((3, 2)));
        let fixtures = vec![fixture_for_tests(1, 2, true)];
        let mut counts = ScoreCounts::default();
        let scored = apply_results(&fixtures, &[], &summaries, &HashMap::new(), &mut counts);
        assert_eq!((scored[0].home_goals, scored[0].away_goals), (Some(3), Some(2)));
        assert_eq!(counts.summaries_used, 1);

        // A key the summaries disagreed about is poisoned, so a packet cannot revive it.
        let mut poisoned = no_summaries();
        poisoned.scores.insert(key, None);
        let packets: HashMap<usize, Option<ScorePair>> = [(0, Some((4, 4)))].into_iter().collect();
        let mut counts = ScoreCounts::default();
        let scored = apply_results(&fixtures, &[], &poisoned, &packets, &mut counts);
        assert_eq!(scored[0].home_goals, None);
        assert_eq!(counts.packets_used, 0);
    }

    /// A run of `rows` stage rows, numbered from one, with the fields the walk recognises.
    fn stage_table(rows: u32) -> Vec<u8> {
        let layout = &fm27::STAGE_TABLE;
        let mut buf = vec![0u8; (i64::from(rows) * layout.row_bytes + 64) as usize];
        for step in 0..i64::from(rows) {
            let at = (step * layout.row_bytes) as usize;
            let stage_id = (step + 1) as u32;
            let put = |buf: &mut Vec<u8>, offset: i64, bytes: [u8; 4]| {
                let start = at + offset as usize;
                buf[start..start + 4].copy_from_slice(&bytes);
            };
            put(&mut buf, layout.previous_stage_id_offset, (stage_id - 1).to_le_bytes());
            put(&mut buf, layout.stage_id_offset, stage_id.to_le_bytes());
            put(&mut buf, layout.stage_id_copy_offset, stage_id.to_le_bytes());
            put(
                &mut buf,
                layout.competition_id_offset,
                (stage_id + 100).to_le_bytes(),
            );
            put(&mut buf, layout.round_offset, 7u32.to_le_bytes());
        }
        buf
    }

    #[test]
    fn the_stage_table_is_found_by_a_chain_and_walked_row_by_row() {
        let layout = &fm27::STAGE_TABLE;
        let game_db = stage_table(layout.chain_rows as u32);
        assert_eq!(find_stage_table_start(&game_db, layout), Some(0));
        let index = read_stage_index(&game_db, layout).expect("the table reads");
        assert_eq!(index.stage_by_id.len(), layout.chain_rows as usize);
        assert_eq!(
            index.stage_by_id.get(&1),
            Some(&StageInfo {
                competition_id: Some(101),
                round_code: Some(7),
            })
        );
        // A row that does not decode resynchronises to the next one, and the gap is counted
        // rather than silently skipped.
        let mut holed = stage_table(layout.chain_rows as u32 + 1);
        let hole_at = (layout.row_bytes * 40 + layout.stage_id_copy_offset) as usize;
        for byte in &mut holed[hole_at..hole_at + 4] {
            *byte = 0xFF;
        }
        let (rows, gaps) = walk_stage_rows(&holed, 0, layout);
        // The one row the hole covers is stepped over, and every row after it is still read.
        assert_eq!(rows.len(), layout.chain_rows as usize);
        assert_eq!(gaps, 1);
    }

    #[test]
    fn a_summary_object_states_its_rows_and_their_grammar() {
        let layout = &fm27::MATCH_SUMMARIES;
        let mut game_db = vec![0u8; 256];
        let at = 0i64;
        let header = at + layout.header_bytes;
        game_db[(at + layout.uid_offset) as usize..(at + layout.uid_offset + 4) as usize]
            .copy_from_slice(&9u32.to_le_bytes());
        game_db[(at + layout.uid_copy_offset) as usize..(at + layout.uid_copy_offset + 4) as usize]
            .copy_from_slice(&9u32.to_le_bytes());
        game_db[(at + layout.header_word_offset) as usize
            ..(at + layout.header_word_offset + 4) as usize]
            .copy_from_slice(&0u32.to_le_bytes());
        assert!(summary_header_is_sound(&game_db, at, layout));
        // A uid that disagrees with its copy is not a header.
        game_db[(at + layout.uid_copy_offset) as usize..(at + layout.uid_copy_offset + 4) as usize]
            .copy_from_slice(&10u32.to_le_bytes());
        assert!(!summary_header_is_sound(&game_db, at, layout));
        game_db[(at + layout.uid_copy_offset) as usize..(at + layout.uid_copy_offset + 4) as usize]
            .copy_from_slice(&9u32.to_le_bytes());

        // One row: the lead byte, the date, the competition and both teams, then a goal pair.
        game_db[(header + layout.lead_byte_offset) as usize] =
            layout.lead_byte_value as u8;
        let date = [1u8, 0, 0xEB, 0x07];
        game_db[(header + layout.date_offset) as usize..(header + layout.date_offset + 4) as usize]
            .copy_from_slice(&date);
        let word_at = |offset: i64, value: u32, game_db: &mut Vec<u8>| {
            let start = (header + offset) as usize;
            game_db[start..start + 4].copy_from_slice(&value.to_le_bytes());
        };
        word_at(layout.competition_id_offset, 6_980, &mut game_db);
        word_at(layout.home_team_id_offset, 41_100, &mut game_db);
        word_at(layout.away_team_id_offset, 41_245, &mut game_db);
        game_db[(header + layout.home_goals_offset) as usize] = 2;
        game_db[(header + layout.away_goals_offset) as usize] = 1;
        // The two trailing arrays are empty, and the object closes on a decodable date.
        let mut after = header + layout.record_bytes;
        for _ in 0..layout.trailing_array_count {
            game_db[after as usize..(after + 4) as usize].copy_from_slice(&0u32.to_le_bytes());
            after += 4;
        }
        game_db[after as usize..(after + 4) as usize].copy_from_slice(&date);
        let (rows, end) = walk_summary_object(&game_db, at, 1, layout).expect("the object closes");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, (2, 1));
        assert_eq!(end, after + 4);
        // A row whose lead byte is wrong ends the object rather than being read as a score.
        game_db[(header + layout.lead_byte_offset) as usize] = 2;
        assert!(walk_summary_object(&game_db, at, 1, layout).is_none());
    }
}
