//! Read calendar anchors, continuation packets and table-owned cache records.

use crate::container::{Error, Result};
use crate::layouts::FixtureCalendarLayout;
use crate::scan::{MISSING_REFERENCE, for_each_match};

use super::{byte_at, game_date, slice_at, u16_at, u32_at, u64_at};

/// One fixture calendar record as stored, with the region-relative offset it was found at.
///
/// The kick-off date stays as the two raw words the record holds, so the streaming pass does no
/// date arithmetic, and `round_index` stays raw so the layout's no-round value still reads as
/// itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RawFixture {
    pub(super) span_offset: i64,
    pub(super) stage_id: Option<u32>,
    pub(super) stadium_ordinal: Option<u32>,
    pub(super) home_team_id: u32,
    pub(super) away_team_id: u32,
    pub(super) packed_kick_off: u16,
    pub(super) kick_off_year: u16,
    pub(super) season_start_year: Option<u16>,
    pub(super) referee_id: Option<u32>,
    pub(super) round_index: u8,
    pub(super) played: bool,
    pub(super) date2: u32,
    pub(super) phase: u8,
    pub(super) leg: u8,
    pub(super) r39_42: u32,
    pub(super) match_rules_template: [u8; 3],
    pub(super) r47_54: u64,
}

/// Calendar rows framed exactly between two records the strict scan accepted.
#[derive(Debug, Clone)]
pub(super) struct RawFixtureContinuation {
    pub(super) left_offset: i64,
    pub(super) right_offset: i64,
    pub(super) fixtures: Vec<RawFixture>,
}

/// The result-presence prefix owned by one complete physical calendar record.
#[derive(Debug, Clone, Copy)]
pub(super) struct RawFixturePresence {
    pub(super) span_offset: i64,
    pub(super) played: bool,
}

/// A counted packet's score for its following physical calendar record. Both goals are None
/// when the packet's score fields are not ones it can vouch for, which leaves the score to
/// another source rather than to a guess.
#[derive(Debug, Clone, Copy)]
pub(super) struct RawFixtureScore {
    pub(super) span_offset: i64,
    pub(super) goals: Option<(u8, u8)>,
}

/// Everything the strict fixture scan needs from a layout, derived once.
pub(super) struct FixtureScan<'a> {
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
    pub(super) core_end: i64,
    /// How far back a window must start for a record straddling its first byte to be found.
    pub(super) search_back_bytes: usize,
}

impl<'a> FixtureScan<'a> {
    pub(super) fn new(layout: &'a FixtureCalendarLayout, clock_year: u16) -> Result<Self> {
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
pub(super) fn read_record(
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
pub(super) fn collect_fixture_records(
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
            let played =
                byte_at(window, record_start + layout.played_offset).is_some_and(|byte| byte != 0);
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
pub(super) struct Continuation {
    pub(super) left: Option<i64>,
    cursor: i64,
    core: Option<RawFixture>,
    pub(super) pending: Vec<RawFixture>,
    next_score: Option<(u8, u8)>,
    pub(super) pending_scores: Vec<RawFixtureScore>,
    next_played: Option<bool>,
    pub(super) pending_presence: Vec<RawFixturePresence>,
}

impl Continuation {
    pub(super) const EMPTY: Continuation = Continuation {
        left: None,
        cursor: 0,
        core: None,
        pending: Vec::new(),
        next_score: None,
        pending_scores: Vec::new(),
        next_played: None,
        pending_presence: Vec::new(),
    };

    pub(super) fn reset(&mut self, anchor: Option<&RawFixture>) {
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
    pub(super) fn advance(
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
                    byte_at(
                        window,
                        header_at + layout.secondary_optional_home_goals_offset,
                    )
                    .unwrap_or_default(),
                    byte_at(
                        window,
                        header_at + layout.secondary_optional_away_goals_offset,
                    )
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
                self.cursor = origin + header_at + layout.secondary_header_bytes + items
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
pub(super) struct CacheState {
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
pub(super) enum CacheStep {
    Pending,
    Finished(Vec<i64>),
}

impl CacheState {
    pub(super) fn new(cursor: i64, limit: i64) -> Self {
        CacheState {
            cursor,
            limit,
            phase: CachePhase::Vector,
            list_number: 0,
            remaining: 0,
            offsets: Vec::new(),
        }
    }

    pub(super) fn advance(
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
                    let Some(count) = byte_at(window, at + layout.cache_vector_count_offset) else {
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
                    self.cursor += layout.secondary_header_bytes
                        + i64::from(count) * layout.secondary_item_bytes;
                    self.phase = CachePhase::Core;
                }
                CachePhase::Core => {
                    let record = at + record_from_packet;
                    let suffix_at = record + layout.cache_primary_suffix_offset;
                    if byte_at(window, at) != Some(layout.marker_byte_value as u8)
                        || game_date(window, record + layout.kick_off_date_offset).is_none()
                        || slice_at(window, suffix_at, layout.cache_primary_suffix.len() as i64)
                            != Some(layout.cache_primary_suffix)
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
