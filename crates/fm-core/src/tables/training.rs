//! The `training` and `mentoring` tables: the calendars and mentoring groups of the club the
//! save's manager runs, read from **one** walk of `training_man`.
//!
//! Ported from `fmsave`'s `readers/training.py` and `models/training.py`, quirks included. The
//! save keeps one calendar per **team**, not one per club: the club the human manager runs has
//! one for its first team, its reserves, its youth side and the teams it fields at the clubs it
//! controls, and no other club has any at all. Both tables come out of the same bytes, so they
//! are built together: [`read_from`] walks the section once and returns the calendars and the
//! mentoring groups of that walk, and [`ReadSession`](crate::ReadSession) caches the pair so an
//! import of both tables pays for one walk rather than two.
//!
//! **The section is a header list, then one variable-length block per team of that club, then
//! tens of kilobytes of other data.** Nothing is searched for to reach a block: the header
//! list's own count says where the first one starts, and each block ends where its mentoring
//! groups do. What ends the walk is the blocks running out, which the save marks by following
//! the last one with bytes that are not another block of a team of that club; starting one byte
//! or four bytes late parses no block at all.
//!
//! **Inside a block the calendar is the part worth being careful about.** Each weekly record is
//! a lead byte, **the week's own start date**, seven day blocks of session codes, the schedule
//! name and a trailer. The fixed part is 73 bytes on FM26, 80 on early FM27 and 81 on
//! 27.2.1. Read four bytes short and a record ends inside the next one, so
//! the walk falls apart rather than quietly pairing each name with the following week. The date
//! comes **before** the name it belongs to: a manager's own Training screen showed the schedule
//! this pairing gives a week and not the one the other pairing would.
//!
//! **Each week also holds its seven days, three sessions a day**, in the order the Training
//! screen lists them. A session is a stored code, and its label is the code's own name: FM27
//! names eleven of them and every other code, including **every** FM26 code, reads `unknown`
//! with its raw number kept.
//!
//! The library of the manager's saved schedules sits after the last block at no fixed distance,
//! so it is the one thing found by shape: the run of bytes that precedes a group's entry count,
//! followed by entries that all decode. Nothing looks at any text to find it, and a section
//! holding no such run simply has no library. **Only FM26 has one**: on FM27 the reference does
//! not search at all and every row carries `null`, which is what [`Schedule`] being `None`
//! means here too — an observed empty library is an empty list, not `null`.
//!
//! A member of a mentoring group is a **player record index plus one**, resolved through the
//! player pass. A selector naming no record leaves that entry's uid and name empty and keeps
//! its position, and the reference's own mentoring table comes back with no rows at all on a
//! live save, so nothing here depends on a row existing.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, find_bytes, u16_at, u32_at};
use crate::clubs::ClubIndex;
use crate::container::{Error, Result};
use crate::finances::day_number;
use crate::info::{Date, SaveInfo, decode_date, length_prefixed};
use crate::json;
use crate::layouts::{TrainingLayout, fm26, fm27};
use crate::players::Player;

/// The section the calendars and mentoring groups are stored in.
const TRAINING_SECTION: &str = "training_man";

/// The bytes a stored length word or a dated word takes.
const WORD_BYTES: i64 = 4;

/// Where the training calendars, mentoring groups and saved schedules of one game edition sit,
/// or None for an edition this reader does not carry.
pub fn training_layout(major: u16) -> Option<&'static TrainingLayout> {
    match major {
        26 => Some(&fm26::TRAINING),
        27 => Some(&fm27::TRAINING),
        _ => None,
    }
}

/// The training layout of the save's game, or the error `fm` reports when it carries none.
pub fn training_layout_for(info: &SaveInfo) -> Result<&'static TrainingLayout> {
    if info.measured_272_read(TRAINING_SECTION, 32) {
        return Ok(&fm27::TRAINING_27_2);
    }
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(training_layout)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no training layout for",
                info.game
            ))
        })
}

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("{TRAINING_SECTION}: {message}"))
}

fn unsupported(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("{TRAINING_SECTION}: {message}"))
}

/// One session of one day: the code as the save stores it and the label that code has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    /// The stored code.
    pub code: u16,
    /// The code's name, or `unknown` for a code no Training screen has named.
    pub label: &'static str,
}

/// One day of a week of a team's training calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    /// The date, which is the week's start plus the day's place in the week; None when the
    /// week's start does not decode.
    pub day: Option<Date>,
    /// The day's sessions in the order the Training screen lists them, top to bottom.
    pub sessions: Vec<Session>,
}

/// One week of a team's training calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Week {
    /// The day the week starts, None when the stored date does not decode.
    pub week_start: Option<Date>,
    /// Name of the schedule the week runs, exactly as the save holds it.
    pub schedule_name: String,
    /// The week's seven days in calendar order, starting on [`Self::week_start`].
    pub days: Vec<Day>,
}

/// One schedule in the manager's own library of saved schedules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    /// The folder the schedule is filed under.
    pub folder: String,
    /// The schedule's name.
    pub name: String,
    /// The id the save stores with the schedule, which is not the key a week's name matches on.
    pub schedule_id: u32,
}

/// One team's training calendar, with the library of schedules the save holds beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamTraining {
    /// The team whose calendar this is, as the save stores it.
    pub team_id: u32,
    /// Uid of the club that fields [`Self::team_id`], None for a team no club lists.
    pub club_uid: Option<u32>,
    /// Denormalised full name of [`Self::club_uid`].
    pub club_name: Option<String>,
    /// The team's place in that club's own team list, 0 for its first team.
    pub team_slot: Option<u32>,
    /// Every week of the calendar, in stored order.
    pub weeks: Vec<Week>,
    /// The schedules the manager has saved, or None where reading the library is unsupported.
    /// One library is stored per save rather than per team, so every row carries the same one.
    pub schedule_library: Option<Vec<Schedule>>,
    /// The number the team's next mentoring group will get: 0 while the team has never had
    /// one, and otherwise one past the highest number it has issued, which a dissolved group
    /// does not give back. None where the layout stores no such word (FM26). The reference
    /// export has no key for it, so [`Self::json_line`] leaves it out.
    pub next_mentoring_group_number: Option<u32>,
}

impl TeamTraining {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `TeamTraining`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(256);
        json::object(&mut out, |out| {
            out.number("team_id", u64::from(self.team_id));
            out.optional_number("club_uid", self.club_uid.map(u64::from));
            out.optional_text("club_name", self.club_name.as_deref());
            out.optional_number("team_slot", self.team_slot.map(u64::from));
            out.array("weeks", &self.weeks, |out, week| week.push_json(out));
            out.field("schedule_library", |out| match &self.schedule_library {
                Some(schedules) => {
                    json::array(out, schedules, |out, schedule| schedule.push_json(out))
                }
                None => out.push_str("null"),
            });
        });
        out
    }
}

impl Week {
    fn push_json(&self, out: &mut String) {
        json::object(out, |out| {
            out.optional_date("week_start", self.week_start);
            out.text("schedule_name", &self.schedule_name);
            out.array("days", &self.days, |out, day| day.push_json(out));
        });
    }
}

impl Day {
    fn push_json(&self, out: &mut String) {
        json::object(out, |out| {
            out.optional_date("day", self.day);
            // A coded value is two columns in the reference's export: its label texts and its
            // raw numbers, both lists in the same order.
            out.array("sessions", &self.sessions, |out, session| {
                json::push_json_string(out, session.label);
            });
            out.array("sessions_code", &self.sessions, |out, session| {
                out.push_str(&session.code.to_string());
            });
        });
    }
}

impl Schedule {
    fn push_json(&self, out: &mut String) {
        json::object(out, |out| {
            out.text("folder", &self.folder);
            out.text("name", &self.name);
            out.object("unknown", |unknown| {
                unknown.number("schedule_id", u64::from(self.schedule_id));
            });
        });
    }
}

/// One mentoring group of one team of the managed club.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentoringGroup {
    /// The team the group belongs to, as the save stores it.
    pub team_id: u32,
    /// Uid of the club that fields [`Self::team_id`], None for a team no club lists.
    pub club_uid: Option<u32>,
    /// Denormalised full name of [`Self::club_uid`].
    pub club_name: Option<String>,
    /// The team's place in that club's own team list.
    pub team_slot: Option<u32>,
    /// The number the save stores with the group.
    pub group_number: u32,
    /// The group's label as the save stores it.
    pub label: String,
    /// Uid of each member, in stored order, None for a member whose selector names no record.
    pub member_uids: Vec<Option<u32>>,
    /// Denormalised name of each entry of [`Self::member_uids`], aligned with it.
    pub member_names: Vec<Option<String>>,
}

impl MentoringGroup {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `MentoringGroup`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(192);
        json::object(&mut out, |out| {
            out.number("team_id", u64::from(self.team_id));
            out.optional_number("club_uid", self.club_uid.map(u64::from));
            out.optional_text("club_name", self.club_name.as_deref());
            out.optional_number("team_slot", self.team_slot.map(u64::from));
            out.number("group_number", u64::from(self.group_number));
            out.text("label", &self.label);
            out.array("member_uids", &self.member_uids, |out, uid| match uid {
                Some(uid) => out.push_str(&uid.to_string()),
                None => out.push_str("null"),
            });
            out.array("member_names", &self.member_names, |out, name| match name {
                Some(name) => json::push_json_string(out, name),
                None => out.push_str("null"),
            });
        });
        out
    }
}

/// Both tables of one save, built from one walk.
pub struct TrainingTables {
    pub training: Vec<TeamTraining>,
    pub mentoring: Vec<MentoringGroup>,
    /// How many entries the section's per-person header list holds.
    header_entries: u32,
    /// How many team blocks the walk read, how many weeks they hold, and how those weeks fell.
    blocks: usize,
    weeks: usize,
    undated_weeks: u32,
    /// How many pairs of consecutive weeks stepped the whole seven days, of those measured.
    week_steps: u32,
    seven_day_steps: u32,
    /// How many teams the managed club fields, which is how many blocks the section claims.
    managed_teams: usize,
    /// How many schedules the library search found.
    library_entries: usize,
    /// Every mentoring member of every group, how many resolved to a record, and how many of
    /// those play for the managed club.
    members: u32,
    members_resolved: u32,
    members_at_club: u32,
    /// The club index and the player pass, which every training row and mentoring member is
    /// named through: one save pays for them here rather than per table.
    shared_ms: f64,
    section_ms: f64,
    walk_ms: f64,
    library_ms: f64,
    build_ms: f64,
}

impl TrainingTables {
    /// The save lists no club for its manager, which holds no calendar at all.
    fn unmanaged() -> Self {
        TrainingTables {
            training: Vec::new(),
            mentoring: Vec::new(),
            header_entries: 0,
            blocks: 0,
            weeks: 0,
            undated_weeks: 0,
            week_steps: 0,
            seven_day_steps: 0,
            managed_teams: 0,
            library_entries: 0,
            members: 0,
            members_resolved: 0,
            members_at_club: 0,
            shared_ms: 0.0,
            section_ms: 0.0,
            walk_ms: 0.0,
            library_ms: 0.0,
            build_ms: 0.0,
        }
    }

    /// Every training row's JSON line, in stored team order.
    pub fn training_json_lines(&self) -> Vec<String> {
        self.training.iter().map(TeamTraining::json_line).collect()
    }

    /// Every mentoring row's JSON line, in stored team then group order.
    pub fn mentoring_json_lines(&self) -> Vec<String> {
        self.mentoring
            .iter()
            .map(MentoringGroup::json_line)
            .collect()
    }

    /// The one-line report `fm` prints to stderr for the `training` table.
    pub fn training_summary(&self) -> String {
        format!(
            "{} team calendars ({} blocks of {} club teams, {} header entries), {} weeks ({} \
             undated, {} of {} steps seven days), {} schedule(s) in {:.1} ms: shared reads \
             {:.1} ms, {TRAINING_SECTION} {:.1} ms, walk {:.1} ms, library {:.1} ms, build \
             {:.1} ms",
            self.training.len(),
            self.blocks,
            self.managed_teams,
            self.header_entries,
            self.weeks,
            self.undated_weeks,
            self.seven_day_steps,
            self.week_steps,
            self.library_entries,
            self.shared_ms + self.section_ms + self.walk_ms + self.library_ms + self.build_ms,
            self.shared_ms,
            self.section_ms,
            self.walk_ms,
            self.library_ms,
            self.build_ms,
        )
    }

    /// The one-line report `fm` prints to stderr for the `mentoring` table.
    pub fn mentoring_summary(&self) -> String {
        format!(
            "{} mentoring groups, {} members ({} resolved, {} at the managed club) from {} team \
             block(s) in {:.1} ms: shared reads {:.1} ms, {TRAINING_SECTION} {:.1} ms, walk \
             {:.1} ms, build {:.1} ms",
            self.mentoring.len(),
            self.members,
            self.members_resolved,
            self.members_at_club,
            self.blocks,
            self.shared_ms + self.section_ms + self.walk_ms + self.library_ms + self.build_ms,
            self.shared_ms,
            self.section_ms,
            self.walk_ms,
            self.build_ms,
        )
    }
}

/// One team's block as the section stores it, before any club or player join.
#[derive(Debug, Clone)]
struct RawBlock {
    team_id: u32,
    weeks: Vec<Week>,
    /// One `(group number, label, member selectors)` per mentoring group, with each selector
    /// exactly as stored: a player's record index plus one.
    groups: Vec<(u32, String, Vec<u32>)>,
    /// The word after the groups: the number the team's next mentoring group will get.
    next_group_number: Option<u32>,
}

/// What the block walk counted, and where it stopped.
#[derive(Debug, Clone, Copy, Default)]
struct WalkCounts {
    header_entries: u32,
    blocks: u32,
    weeks: u32,
    week_steps: u32,
    seven_day_steps: u32,
    undated_weeks: u32,
    /// The offset the walk stopped at, which is where the search for the library starts.
    blocks_end: i64,
}

/// A stored code's label, named only where the layout's codes are the ones the game names.
fn session_label(code: u16, labels_supported: bool) -> &'static str {
    if !labels_supported {
        return "unknown";
    }
    match code {
        0 => "passing_style",
        1 => "build_up",
        2 => "chance_creation",
        5 => "pressing_intensity",
        6 => "pressing_trap",
        300 => "rest",
        301 => "recovery",
        302 => "light_conditioning",
        303 => "conditioning",
        402 => "travel",
        500 => "match",
        _ => "unknown",
    }
}

/// The date `days` after `start`, which is how a week's days are placed.
fn add_days(start: Date, days: i64) -> Date {
    let mut date = start;
    let mut remaining = days;
    while remaining > 0 {
        let last_day = i64::from(crate::finances::days_in_month(date.year, date.month));
        if i64::from(date.day) < last_day {
            date.day += 1;
        } else if date.month < 12 {
            date.month += 1;
            date.day = 1;
        } else {
            date.year += 1;
            date.month = 1;
            date.day = 1;
        }
        remaining -= 1;
    }
    date
}

/// A u32 the section must hold, or the error the reference raises when it does not.
fn read_word(section: &[u8], offset: i64, what: &str) -> Result<u32> {
    u32_at(section, offset)
        .ok_or_else(|| layout_mismatch(format!("the section ends before {what}")))
}

/// A length-prefixed string, reported as the offset just past it.
fn read_text<'a>(
    section: &'a [u8],
    offset: i64,
    longest: i64,
    what: &str,
) -> Result<(&'a str, i64)> {
    let Ok(at) = u64::try_from(offset) else {
        return Err(layout_mismatch(format!("{what} starts before the section")));
    };
    let Ok(longest) = u32::try_from(longest) else {
        return Err(layout_mismatch(format!("{what} has no length bound")));
    };
    length_prefixed(section, at, longest)
        .map(|(text, end)| (text, end as i64))
        .map_err(|_| layout_mismatch(format!("{what} does not read as stored text")))
}

/// A length-prefixed string that must hold text, or None where there is none to read.
fn optional_text<'a>(section: &'a [u8], offset: i64, longest: i64) -> Option<(&'a str, i64)> {
    let (text, end) = read_text(section, offset, longest, "a library text").ok()?;
    (!text.is_empty()).then_some((text, end))
}

/// The seven days of the weekly record at `cursor`, whose day blocks the caller checked.
fn read_days(
    section: &[u8],
    cursor: i64,
    layout: &TrainingLayout,
    week_start: Option<Date>,
) -> Result<Vec<Day>> {
    let mut days = Vec::with_capacity(layout.day_block_count.clamp(0, 64) as usize);
    for day_index in 0..layout.day_block_count {
        let day_offset = cursor + layout.day_blocks_offset + day_index * layout.day_block_bytes;
        let sessions_offset = day_offset + layout.day_sessions_offset;
        let mut sessions = Vec::with_capacity(layout.sessions_per_day.clamp(0, 16) as usize);
        for at in 0..layout.sessions_per_day {
            let code = u16_at(section, sessions_offset + at * 2).ok_or_else(|| {
                layout_mismatch("a day's sessions run past the end of the section")
            })?;
            sessions.push(Session {
                code,
                label: session_label(code, layout.session_labels_supported),
            });
        }
        days.push(Day {
            day: week_start.map(|start| add_days(start, day_index)),
            sessions,
        });
    }
    Ok(days)
}

/// One weekly record, and the offset just past it.
fn read_week(section: &[u8], cursor: i64, layout: &TrainingLayout) -> Result<(Week, i64)> {
    let length = section.len() as i64;
    if cursor + layout.week_name_offset + WORD_BYTES > length {
        return Err(layout_mismatch(
            "a weekly record runs past the end of the section",
        ));
    }
    let lead = byte_at(section, cursor).map(i64::from);
    if lead != Some(layout.week_lead_byte) {
        return Err(layout_mismatch(format!(
            "a weekly record starts with {:#04x} rather than {:#04x}",
            lead.unwrap_or(0),
            layout.week_lead_byte
        )));
    }
    if byte_at(section, cursor + layout.week_marker_offset).map(i64::from)
        != Some(layout.week_marker_value)
    {
        return Err(layout_mismatch(
            "a weekly record does not carry its marker byte",
        ));
    }
    for day_index in 0..layout.day_block_count {
        let day_offset = cursor + layout.day_blocks_offset + day_index * layout.day_block_bytes;
        if byte_at(section, day_offset).map(i64::from) != Some(layout.day_block_lead_byte) {
            return Err(layout_mismatch(format!(
                "day {day_index} of a weekly record does not carry its lead byte"
            )));
        }
    }
    let (schedule_name, name_end) = read_text(
        section,
        cursor + layout.week_name_offset,
        layout.longest_name_bytes,
        "a schedule name",
    )?;
    // The name's own end is what the trailer is counted from, so the record's length has one
    // source of truth: the length the save stored, not that length worked out again.
    let record_end = name_end + week_trailer_bytes(layout);
    if record_end > length {
        return Err(layout_mismatch(
            "a weekly record's trailer runs past the end of the section",
        ));
    }
    let week_start = decode_date(section, (cursor + layout.week_date_offset).max(0) as u64);
    let days = read_days(section, cursor, layout, week_start)?;
    Ok((
        Week {
            week_start,
            schedule_name: schedule_name.to_owned(),
            days,
        },
        record_end,
    ))
}

/// The bytes of a weekly record that follow its schedule name.
fn week_trailer_bytes(layout: &TrainingLayout) -> i64 {
    layout.week_record_fixed_bytes - layout.week_name_offset - WORD_BYTES
}

/// One mentoring group, and the offset just past it.
fn read_group(
    section: &[u8],
    cursor: i64,
    layout: &TrainingLayout,
) -> Result<((u32, String, Vec<u32>), i64)> {
    if cursor + 6 > section.len() as i64 {
        return Err(layout_mismatch(
            "a mentoring group runs past the end of the section",
        ));
    }
    let lead = byte_at(section, cursor).map(i64::from);
    if lead != Some(layout.group_lead_byte) {
        return Err(layout_mismatch(format!(
            "a mentoring group starts with {:#04x} rather than {:#04x}",
            lead.unwrap_or(0),
            layout.group_lead_byte
        )));
    }
    let group_number = read_word(section, cursor + 1, "a mentoring group's number")?;
    let mut label_offset = cursor + 1 + WORD_BYTES;
    if let Some(marker) = layout.group_label_marker {
        if byte_at(section, label_offset).map(i64::from) != Some(marker) {
            return Err(layout_mismatch(
                "a mentoring group does not carry its label marker",
            ));
        }
        label_offset += 1;
    }
    let (label, after_label) = read_text(
        section,
        label_offset,
        layout.longest_name_bytes,
        "a mentoring group's label",
    )?;
    let member_count = read_word(section, after_label, "a mentoring group's member count")?;
    if i64::from(member_count) > layout.most_members_per_group {
        return Err(layout_mismatch(format!(
            "a mentoring group claims {member_count} members, more than the {} a group may hold",
            layout.most_members_per_group
        )));
    }
    let members_offset = after_label + WORD_BYTES;
    let members_bytes = i64::from(member_count) * WORD_BYTES;
    if members_offset + members_bytes > section.len() as i64 {
        return Err(layout_mismatch(format!(
            "a mentoring group claims {member_count} members and the section ends first"
        )));
    }
    let mut members = Vec::with_capacity(member_count as usize);
    for at in 0..i64::from(member_count) {
        members.push(
            u32_at(section, members_offset + at * WORD_BYTES)
                .ok_or_else(|| layout_mismatch("a mentoring group's member is not readable"))?,
        );
    }
    Ok((
        (group_number, label.to_owned(), members),
        members_offset + members_bytes,
    ))
}

/// The word after a block's mentoring groups, and the offset past it.
///
/// On FM27 the four bytes are the number the team's next mentoring group will get: 0 while the
/// team has never had a group, otherwise one past the highest number it has issued. Every save
/// measured agrees (no group ever: 0; group 1: 2; group 1 dissolved: still 2; groups 1 and 2:
/// 3), so a group whose number is not below the word is a layout this reader does not know,
/// and raises rather than pairing groups with the wrong counter. A layout with no trailer
/// stores no counter.
fn read_block_trailer(
    section: &[u8],
    cursor: i64,
    layout: &TrainingLayout,
    groups: &[(u32, String, Vec<u32>)],
) -> Result<(Option<u32>, i64)> {
    let trailer_end = cursor + layout.block_trailer_bytes;
    if trailer_end > section.len() as i64 {
        return Err(layout_mismatch(
            "a block's trailer runs past the end of the section",
        ));
    }
    let next_group_number = match layout.block_trailer_bytes {
        0 => None,
        WORD_BYTES => Some(read_word(
            section,
            cursor,
            "a block's next mentoring group number",
        )?),
        bytes => {
            return Err(unsupported(format!(
                "a {bytes}-byte block trailer is not a shape this reader knows"
            )));
        }
    };
    if let Some(next) = next_group_number
        && let Some((number, _, _)) = groups.iter().find(|(number, _, _)| *number >= next)
    {
        return Err(layout_mismatch(format!(
            "mentoring group {number} is not below the block's next group number {next}"
        )));
    }
    Ok((next_group_number, trailer_end))
}

/// The team id of the block at `cursor`, or None when no block of the club starts there.
fn block_starts_here(
    section: &[u8],
    cursor: i64,
    club_team_ids: &HashSet<u32>,
    seen_team_ids: &HashSet<u32>,
) -> Option<u32> {
    if cursor < 0 {
        return None;
    }
    let team_id = u32_at(section, cursor)?;
    (club_team_ids.contains(&team_id) && !seen_team_ids.contains(&team_id)).then_some(team_id)
}

/// Every team block the section holds, in stored order, with what the walk counted.
///
/// The walk stops as soon as the bytes at the cursor are not a block of a team of the managed
/// club it has not already read, which is how the last block is recognised: no count says how
/// many blocks there are. A block it has committed to and then cannot read is a layout that has
/// moved, and raises.
fn walk_blocks(
    section: &[u8],
    club_team_ids: &HashSet<u32>,
    layout: &TrainingLayout,
) -> Result<(Vec<RawBlock>, WalkCounts)> {
    let length = section.len() as i64;
    let header_entries = read_word(
        section,
        layout.header_count_offset,
        "its header entry count",
    )?;
    if header_entries != 0 && !layout.header_entries_supported {
        return Err(unsupported(
            "nonempty training header entries are not supported by this layout",
        ));
    }
    let blocks_offset = layout.header_list_offset
        + layout.header_entry_bytes * i64::from(header_entries)
        + layout.header_gap_bytes;
    if blocks_offset > length {
        return Err(layout_mismatch(format!(
            "the section holds {length} bytes, too few for the {header_entries} header entries \
             it claims and a team block after them"
        )));
    }
    let mut blocks: Vec<RawBlock> = Vec::new();
    let mut seen_team_ids: HashSet<u32> = HashSet::new();
    let mut counts = WalkCounts {
        header_entries,
        blocks_end: blocks_offset,
        ..WalkCounts::default()
    };
    let mut cursor = blocks_offset;
    loop {
        let Some(team_id) = block_starts_here(section, cursor, club_team_ids, &seen_team_ids)
        else {
            break;
        };
        let lead_offset = cursor + WORD_BYTES;
        if lead_offset >= length
            || byte_at(section, lead_offset).map(i64::from) != Some(layout.block_lead_byte)
        {
            break;
        }
        let entry_count = read_word(section, lead_offset + 1, "a block's entry count")?;
        let entries_offset = lead_offset + 1 + WORD_BYTES;
        let weeks_count_offset = entries_offset + i64::from(entry_count) * layout.block_entry_bytes;
        if weeks_count_offset + WORD_BYTES > length {
            return Err(layout_mismatch(format!(
                "a block claims {entry_count} entries and the section ends first"
            )));
        }
        for entry_index in 0..i64::from(entry_count) {
            let entry_offset = entries_offset + entry_index * layout.block_entry_bytes;
            if byte_at(section, entry_offset).map(i64::from) != Some(layout.block_entry_lead_byte) {
                return Err(layout_mismatch(format!(
                    "entry {entry_index} of a block does not carry its lead byte"
                )));
            }
        }
        let stored_week_count = read_word(section, weeks_count_offset, "a block's week count")?;
        let mut weeks: Vec<Week> = Vec::new();
        let mut position = weeks_count_offset + WORD_BYTES;
        for _week_index in 0..stored_week_count {
            let (week, next) = read_week(section, position, layout)?;
            weeks.push(week);
            position = next;
        }
        let group_count_offset = position + layout.block_tail_bytes;
        let stored_group_count = read_word(
            section,
            group_count_offset,
            "a block's mentoring group count",
        )?;
        if stored_group_count != 0 && !layout.mentoring_groups_supported {
            return Err(unsupported(
                "nonempty training mentoring groups are not supported by this layout",
            ));
        }
        let mut groups: Vec<(u32, String, Vec<u32>)> = Vec::new();
        let mut position = group_count_offset + WORD_BYTES;
        for _group_index in 0..stored_group_count {
            let (group, next) = read_group(section, position, layout)?;
            groups.push(group);
            position = next;
        }
        let (next_group_number, position) = read_block_trailer(section, position, layout, &groups)?;
        counts.weeks += weeks.len() as u32;
        counts.undated_weeks += weeks
            .iter()
            .filter(|week| week.week_start.is_none())
            .count() as u32;
        for pair in weeks.windows(2) {
            let (Some(earlier), Some(later)) = (pair[0].week_start, pair[1].week_start) else {
                continue;
            };
            counts.week_steps += 1;
            if day_number(later) - day_number(earlier) == layout.seven_day_step {
                counts.seven_day_steps += 1;
            }
        }
        seen_team_ids.insert(team_id);
        blocks.push(RawBlock {
            team_id,
            weeks,
            groups,
            next_group_number,
        });
        counts.blocks += 1;
        counts.blocks_end = position;
        if position >= length
            || byte_at(section, position).map(i64::from) != Some(layout.block_terminator)
        {
            break;
        }
        cursor = position + 1;
    }
    Ok((blocks, counts))
}

/// One saved schedule and the offset past it, or None when no entry starts at `cursor`.
fn library_entry(section: &[u8], cursor: i64, layout: &TrainingLayout) -> Option<(Schedule, i64)> {
    let length = section.len() as i64;
    let folder_offset = cursor + layout.library_folder_offset;
    if folder_offset + WORD_BYTES > length {
        return None;
    }
    if byte_at(section, cursor).map(i64::from) != Some(layout.library_entry_lead_byte) {
        return None;
    }
    let stored_word = u32_at(section, cursor + layout.library_entry_word_offset)?;
    if i64::from(stored_word) != layout.library_entry_word_value {
        return None;
    }
    if byte_at(section, cursor + layout.library_entry_marker_offset).map(i64::from)
        != Some(layout.library_entry_marker_value)
    {
        return None;
    }
    for day_index in 0..layout.day_block_count {
        let day_offset =
            cursor + layout.library_day_blocks_offset + day_index * layout.day_block_bytes;
        if byte_at(section, day_offset).map(i64::from) != Some(layout.day_block_lead_byte) {
            return None;
        }
    }
    let (folder, after_folder) = optional_text(section, folder_offset, layout.longest_name_bytes)?;
    if after_folder + WORD_BYTES > length {
        return None;
    }
    let schedule_id = u32_at(section, after_folder)?;
    let (name, after_name) = optional_text(
        section,
        after_folder + WORD_BYTES,
        layout.longest_name_bytes,
    )?;
    Some((
        Schedule {
            folder: folder.to_owned(),
            name: name.to_owned(),
            schedule_id,
        },
        after_name,
    ))
}

/// One count-prefixed group of saved schedules, or None when none starts at `cursor`.
fn library_group(
    section: &[u8],
    cursor: i64,
    layout: &TrainingLayout,
) -> Option<(Vec<Schedule>, i64)> {
    let entry_count = u32_at(section, cursor)?;
    if i64::from(entry_count) > layout.most_library_entries {
        return None;
    }
    let mut schedules = Vec::new();
    let mut position = cursor + WORD_BYTES;
    for _entry_index in 0..entry_count {
        let (schedule, next) = library_entry(section, position, layout)?;
        schedules.push(schedule);
        position = next;
    }
    Some((schedules, position))
}

/// The saved schedules the section holds after its last team block, in stored order.
///
/// Empty when nothing after the blocks has the shape of a group of saved schedules, which is
/// what a save with no schedule of the manager's own looks like. Nothing raises here: the
/// library is found by shape, so bytes that are not a group are simply not one.
fn locate_schedule_library(
    section: &[u8],
    blocks_end: i64,
    layout: &TrainingLayout,
) -> Vec<Schedule> {
    let prefix = layout.library_group_prefix;
    if prefix.is_empty() {
        return Vec::new();
    }
    let length = section.len() as i64;
    let mut schedules: Vec<Schedule> = Vec::new();
    let mut position = blocks_end.max(0);
    while position < length {
        let Some(found) = find_bytes(section, prefix, position, length) else {
            break;
        };
        match library_group(section, found + prefix.len() as i64, layout) {
            None => position = found + 1,
            Some((group_schedules, group_end)) => {
                schedules.extend(group_schedules);
                position = group_end;
            }
        }
    }
    schedules
}

/// Every mentoring member counted while the rows were built.
#[derive(Debug, Clone, Copy, Default)]
struct Members {
    members: u32,
    resolved: u32,
    at_club: u32,
}

/// One row per block and one per mentoring group, with their club and player joins.
///
/// A team the managed club fields at a club it controls maps to the managed club itself, with
/// the slot that team holds in the managed club's own list, because that is the club whose
/// training screen shows it. A member whose stored selector names no player record leaves that
/// entry's uid and name empty and is counted.
fn build_tables(
    blocks: Vec<RawBlock>,
    library: Option<Vec<Schedule>>,
    clubs: &ClubIndex,
    players: &[Player],
    player_by_uid: &HashMap<u32, usize>,
    record_uids: &[u32],
    position_by_pindex: &HashMap<u32, usize>,
    managed_club_uid: u32,
) -> (Vec<TeamTraining>, Vec<MentoringGroup>, Members) {
    let mut team_rows = Vec::with_capacity(blocks.len());
    let mut group_rows = Vec::new();
    let mut counted = Members::default();
    for block in blocks {
        let listed_club = clubs
            .affiliate_team_to_club
            .get(&block.team_id)
            .or_else(|| clubs.team_to_club.get(&block.team_id));
        let (club_uid, team_slot) = match listed_club {
            Some(&(club_uid, team_slot)) => (Some(club_uid), Some(team_slot)),
            None => (None, None),
        };
        let club_name = club_uid
            .and_then(|uid| clubs.club(uid))
            .map(|club| club.name.clone());
        team_rows.push(TeamTraining {
            team_id: block.team_id,
            club_uid,
            club_name: club_name.clone(),
            team_slot,
            weeks: block.weeks,
            schedule_library: library.clone(),
            next_mentoring_group_number: block.next_group_number,
        });
        for (group_number, label, selectors) in block.groups {
            let mut member_uids = Vec::with_capacity(selectors.len());
            let mut member_names = Vec::with_capacity(selectors.len());
            for selector in selectors {
                counted.members += 1;
                // A selector is a record index plus one, so index 0 names record 0.
                let position = position_by_pindex.get(&selector.wrapping_sub(1));
                let Some(&position) = position else {
                    member_uids.push(None);
                    member_names.push(None);
                    continue;
                };
                // The uid is the record index's, and the name is the player record that uid
                // names, found through the player pass rather than by position: the two passes
                // are separate reads of the same records, and the reference joins them on the
                // uid.
                let Some(&player_uid) = record_uids.get(position) else {
                    member_uids.push(None);
                    member_names.push(None);
                    continue;
                };
                counted.resolved += 1;
                let player = player_by_uid
                    .get(&player_uid)
                    .and_then(|&at| players.get(at));
                if player.is_some_and(|player| player.club_uid == Some(managed_club_uid)) {
                    counted.at_club += 1;
                }
                member_uids.push(Some(player_uid));
                member_names.push(player.and_then(|player| player.name.clone()));
            }
            group_rows.push(MentoringGroup {
                team_id: block.team_id,
                club_uid,
                club_name: club_name.clone(),
                team_slot,
                group_number,
                label,
                member_uids,
                member_names,
            });
        }
    }
    (team_rows, group_rows, counted)
}

/// Read both tables of one open save from one walk of its training section.
pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TrainingTables> {
    let layout = training_layout_for(session.info)?;
    let managed = session.managed_clubs()?;
    // Whether the save lists a club for its manager decides whether there is anything to read:
    // the section holds one calendar per team of that club and nothing else.
    let Some(managed_club_uid) = managed.clubs.first().map(|club| club.club_uid) else {
        return Ok(TrainingTables::unmanaged());
    };
    let started = Instant::now();
    // Every row carries a club name and every member a player name, so both tables are read
    // through the readers that enforce their own checks rather than through the indexes behind
    // them.
    let clubs = &session.clubs()?.index;
    let players = session.players()?.table.players.as_slice();
    let records = &session.player_index()?.records;
    let club_team_ids: HashSet<u32> = clubs
        .club(managed_club_uid)
        .map(|club| club.teams.iter().map(|team| team.team_id).collect())
        .unwrap_or_default();
    let managed_teams = club_team_ids.len();
    let shared_ms = started.elapsed().as_secs_f64() * 1000.0;

    let section_started = Instant::now();
    let section = session.container.section(TRAINING_SECTION)?;
    let section_ms = section_started.elapsed().as_secs_f64() * 1000.0;

    let walk_started = Instant::now();
    let (blocks, counts) = walk_blocks(&section, &club_team_ids, layout)?;
    let walk_ms = walk_started.elapsed().as_secs_f64() * 1000.0;

    let library_started = Instant::now();
    // An FM27 save keeps no library the reference reads, and it does not search for one either:
    // the absence is `null` in every row, not an observed empty library.
    let library = if session.info.game == "FM27" {
        None
    } else {
        Some(locate_schedule_library(&section, counts.blocks_end, layout))
    };
    let library_ms = library_started.elapsed().as_secs_f64() * 1000.0;

    let build_started = Instant::now();
    // A pindex appears in one record only, which the player scan enforces, so each maps to one
    // position and no member's selector can be ambiguous.
    let position_by_pindex: HashMap<u32, usize> = records
        .pindexes
        .iter()
        .enumerate()
        .map(|(position, &pindex)| (pindex, position))
        .collect();
    // A save with no mentoring group at all — every save this reader has been measured on —
    // resolves no member, so the uid index over the player pass is built only where a selector
    // actually asks for one.
    let player_by_uid: HashMap<u32, usize> = if blocks.iter().any(|block| !block.groups.is_empty())
    {
        players
            .iter()
            .enumerate()
            .map(|(position, player)| (player.uid, position))
            .collect()
    } else {
        HashMap::new()
    };
    let library_entries = library.as_ref().map_or(0, Vec::len);
    let (training, mentoring, members) = build_tables(
        blocks,
        library,
        clubs,
        players,
        &player_by_uid,
        &records.uids,
        &position_by_pindex,
        managed_club_uid,
    );
    let build_ms = build_started.elapsed().as_secs_f64() * 1000.0;
    Ok(TrainingTables {
        training,
        mentoring,
        header_entries: counts.header_entries,
        blocks: counts.blocks as usize,
        weeks: counts.weeks as usize,
        undated_weeks: counts.undated_weeks,
        week_steps: counts.week_steps,
        seven_day_steps: counts.seven_day_steps,
        managed_teams,
        library_entries,
        members: members.members,
        members_resolved: members.resolved,
        members_at_club: members.at_club,
        shared_ms,
        section_ms,
        walk_ms,
        library_ms,
        build_ms,
    })
}

#[cfg(test)]
mod tests;
