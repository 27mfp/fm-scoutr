//! The `job-vacancies` table: the open jobs the save's `job_centre` feed still holds.
//!
//! Ported from `fmsave`'s `readers/jobs.py` and `models/jobs.py`'s `JobVacancy`, quirks
//! included. The feed is a small section of records behind a count, and the records follow back
//! to back with no trailer: nothing is searched for, and each record is the layout's
//! `record_bytes` long plus `id_bytes` for every id in its own id list, the byte at
//! `id_count_offset` being how many ids follow.
//!
//! **The section's size is what guards the walk, and it is the only check kept here.** The
//! records the header claims, each sized by its own id count, have to end exactly on the
//! section's last byte. Every per-record test the reference also applies — the tag, the two
//! dates' order, the run of advertised dates, the reserved zero byte and its 0-or-1 neighbour —
//! passes just as well on the next record's bytes, so a start shifted by a whole record fails
//! only that identity. The tag, that neighbour and the reserved byte are not read here at all:
//! none of the three is shipped, and the walk that proves the section already refuses the feeds
//! they would catch.
//!
//! **The feed keeps old rows.** The earliest advertised date on the saves measured is about ten
//! years before the in-game date, so a row is a vacancy the save still remembers rather than one
//! the game lists today, and nothing in a row says whether it has been filled. Rows repeat
//! verbatim — the same team advertised more than once — and a repeat is kept as stored, because
//! nothing inside a record tells one copy from another.
//!
//! A vacancy is keyed on a **team**, whose club comes from the club index's team map rather than
//! from the club index itself, and on a **competition id in the stage id space**, whose name
//! only a supplied name map can give: the save stores no competition name anywhere. Both joins
//! and the team's slot in its club's list are unconfirmed in the reference, and are carried as
//! they read. The stored position is the team's place in that competition's table, and a stored
//! zero means the record holds none, which ships as null and is about a quarter of rows.
//!
//! **The advertised date carries time-of-day bits**, so it is decoded with the scan's date
//! reader, which masks them: it ships as a calendar date and the slot it was stored with ships
//! in `unknown`. The second date's meaning is unsettled, so its four bytes ship as one
//! little-endian int and never as a date. `unknown` holds every key the reference declares for a
//! vacancy, in its order; all five are numbers a record always stores, so none is ever null, and
//! the shape is the reference's rather than the save's.
//!
//! A stored team id of 0 or of the missing-reference word names no team and ships as null, as
//! every other reader that hands out a stored id reads them. The advertised date is judged
//! against the save's in-game clock for the report only, since this reader evaluates no gate.

use std::collections::HashMap;
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, u16_at, u32_at};
use crate::clubs::ClubIndex;
use crate::competitions;
use crate::container::{Container, Error, Result};
use crate::info::{Date, SaveInfo, decode_date, decode_time_slot};
use crate::json;
use crate::layouts::{JobCentreLayout, fm26, fm27};
use crate::scan::MISSING_REFERENCE;

/// The section the vacancies are stored in.
const JOB_CENTRE_SECTION: &str = "job_centre";

/// One vacancy: the row the table publishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobVacancy {
    /// The team the job is at, None where the record names no team.
    pub team_id: Option<u32>,
    /// The club that fields `team_id`, None for a team no club lists.
    pub club_uid: Option<u32>,
    /// The full name of `club_uid`, None wherever `club_uid` is.
    pub club_name: Option<String>,
    /// The team's place in that club's own team list; None when no club fields the team.
    pub team_slot: Option<u32>,
    /// The date the vacancy was advertised, None when the stored date does not decode.
    pub advertised_date: Option<Date>,
    /// The competition the team plays in, in the stage id space.
    pub competition_id: Option<u32>,
    /// The name of `competition_id`, None unless a name map names it.
    pub competition_name: Option<String>,
    /// The team's current position in that competition's table, None where none is stored.
    pub league_position: Option<u32>,
    /// The fields no label has earned, exactly as the record stores them.
    pub unknown: Unknown,
}

/// The five numbers a vacancy stores that no label has earned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unknown {
    /// The role code the vacancy's job title comes from.
    pub role: u8,
    /// The time-of-day slot the advertised date was stored with.
    pub advertised_slot: u16,
    /// The second date's raw four bytes, as one little-endian int.
    pub date_12: u32,
    /// A number with no confirmed meaning.
    pub u20: u16,
    /// The record's 0/1 flag byte.
    pub b24: u8,
}

impl JobVacancy {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `JobVacancy`.
    ///
    /// A vacancy has no `uid` or `id`, so its whole content is what identifies it; the keys are
    /// written in the reference's declaration order, `unknown` last and complete.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(256);
        json::object(&mut out, |out| {
            out.optional_number("team_id", self.team_id.map(u64::from));
            out.optional_number("club_uid", self.club_uid.map(u64::from));
            out.optional_text("club_name", self.club_name.as_deref());
            out.optional_number("team_slot", self.team_slot.map(u64::from));
            out.optional_date("advertised_date", self.advertised_date);
            out.optional_number("competition_id", self.competition_id.map(u64::from));
            out.optional_text("competition_name", self.competition_name.as_deref());
            out.optional_number("league_position", self.league_position.map(u64::from));
            out.object("unknown", |unknown| {
                unknown.number("role", u64::from(self.unknown.role));
                unknown.number("advertised_slot", u64::from(self.unknown.advertised_slot));
                unknown.number("date_12", u64::from(self.unknown.date_12));
                unknown.number("u20", u64::from(self.unknown.u20));
                unknown.number("b24", u64::from(self.unknown.b24));
            });
        });
        out
    }
}

/// The job vacancies of one save.
pub struct JobVacancyTable {
    pub vacancies: Vec<JobVacancy>,
    /// How many records the section's header claimed, which is how many rows it yields.
    pub records: u32,
    /// How many rows named a team some club fields.
    pub teams_resolved: u32,
    /// How many rows stored a league position.
    pub with_league_position: u32,
    /// How many rows have the flag byte set.
    pub flagged: u32,
    /// How many rows were advertised on or before the in-game date; None when the save's
    /// in-game date is unreadable, which is the one measurement the clock is needed for.
    pub on_or_before_clock: Option<u32>,
    pub section_ms: f64,
    pub walk_ms: f64,
    /// The club index, which every row's club join goes through.
    pub clubs_ms: f64,
    /// The stage index and id-pair pass a name map pays for; zero without one.
    pub names_ms: f64,
}

impl JobVacancyTable {
    /// Every row's JSON line, in stored record order.
    pub fn json_lines(&self) -> Vec<String> {
        self.vacancies.iter().map(JobVacancy::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        let clock = match self.on_or_before_clock {
            Some(advertised) => {
                format!("{advertised} advertised on or before the in-game date")
            }
            None => String::from("the in-game date is unreadable"),
        };
        format!(
            "{} vacancies from {} job-centre records in {:.1} ms: walk {:.1} ms, club index {:.1} \
             ms, competition names {:.1} ms (job_centre section {:.1} ms); {} teams resolved, {} \
             with a league position, {} flagged, {clock}",
            self.vacancies.len(),
            self.records,
            self.section_ms + self.walk_ms + self.clubs_ms + self.names_ms,
            self.walk_ms,
            self.clubs_ms,
            self.names_ms,
            self.section_ms,
            self.teams_resolved,
            self.with_league_position,
            self.flagged,
        )
    }
}

/// The job-centre layout of a game edition, or None for an edition this reader does not carry.
pub fn job_centre_layout(major: u16) -> Option<&'static JobCentreLayout> {
    match major {
        26 => Some(&fm26::JOB_CENTRE),
        27 => Some(&fm27::JOB_CENTRE),
        _ => None,
    }
}

/// The job-centre layout of the save's game, or the error `fm` reports when it carries none.
pub fn job_centre_layout_for(info: &SaveInfo) -> Result<&'static JobCentreLayout> {
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(job_centre_layout)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no job-centre layout for",
                info.game
            ))
        })
}

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("{JOB_CENTRE_SECTION}: {message}"))
}

/// Where each stored record starts, once the section's size confirms the stored count.
///
/// The header is the count word and the records' start, whichever ends later. The records the
/// count claims have to fit, and then the walk that sizes each by its own id count has to end
/// exactly on the section's last byte; both are structural, and neither can be satisfied by a
/// start that landed on a neighbouring record's first byte.
fn record_starts(job_centre: &[u8], layout: &JobCentreLayout) -> Result<Vec<i64>> {
    let section_bytes = job_centre.len() as i64;
    let header_end = (layout.count_offset + 4).max(layout.records_offset);
    if header_end > section_bytes {
        return Err(layout_mismatch(format!(
            "the section holds {section_bytes} bytes, too few for its {header_end}-byte header"
        )));
    }
    let stored_count = u32_at(job_centre, layout.count_offset)
        .ok_or_else(|| layout_mismatch("the section is too short to hold its record count"))?;
    let shortest_bytes = layout.records_offset + layout.record_bytes * i64::from(stored_count);
    if shortest_bytes > section_bytes {
        return Err(layout_mismatch(format!(
            "the header claims {stored_count} records, which need at least {shortest_bytes} bytes \
             rather than {section_bytes}"
        )));
    }
    let mut starts = Vec::with_capacity(stored_count as usize);
    let mut cursor = layout.records_offset;
    while (starts.len() as u32) < stored_count {
        if cursor + layout.record_bytes > section_bytes {
            break;
        }
        starts.push(cursor);
        let id_count = byte_at(job_centre, cursor + layout.id_count_offset)
            .ok_or_else(|| layout_mismatch("a record's id count is not readable"))?;
        cursor += layout.record_bytes + layout.id_bytes * i64::from(id_count);
    }
    if starts.len() as u32 != stored_count || cursor != section_bytes {
        return Err(layout_mismatch(format!(
            "the header claims {stored_count} records, which would end at byte {} of a section of \
             {section_bytes} bytes",
            cursor.max(shortest_bytes)
        )));
    }
    Ok(starts)
}

/// One record's stored values, read out of the section before any join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StoredVacancy {
    team_id: Option<u32>,
    role: u8,
    advertised_date: Option<Date>,
    advertised_slot: u16,
    date_12: u32,
    competition_id: Option<u32>,
    u20: u16,
    league_position: Option<u32>,
    flag: u8,
}

/// Read one record: every field from the layout, and the advertised date through the scan's
/// date reader.
///
/// A field in front of the id count sits at its layout offset from the record's start; a field
/// past it sits at its offset plus the bytes of the record's own id list, exactly as the
/// reference's second struct is unpacked. Every read here is inside the record, which the walk
/// has already sized to fit the section, so a failure is a section that changed under us.
fn decode_record(
    job_centre: &[u8],
    record_offset: i64,
    layout: &JobCentreLayout,
) -> Result<StoredVacancy> {
    let unreadable = || layout_mismatch(format!("the record at byte {record_offset} ends early"));
    let id_count =
        byte_at(job_centre, record_offset + layout.id_count_offset).ok_or_else(unreadable)?;
    let tail = record_offset + layout.id_bytes * i64::from(id_count);
    let stored_team =
        u32_at(job_centre, record_offset + layout.team_id_offset).ok_or_else(unreadable)?;
    let role = byte_at(job_centre, record_offset + layout.role_offset).ok_or_else(unreadable)?;
    // The walk leaves every offset it accepts nonnegative, so this cast loses nothing.
    let advertised_at = (record_offset + layout.advertised_offset) as u64;
    let advertised_date = decode_date(job_centre, advertised_at);
    let advertised_slot = decode_time_slot(job_centre, advertised_at).ok_or_else(unreadable)?;
    let date_12 =
        u32_at(job_centre, record_offset + layout.date_12_offset).ok_or_else(unreadable)?;
    let stored_competition =
        u16_at(job_centre, tail + layout.competition_offset).ok_or_else(unreadable)?;
    let u20 = u16_at(job_centre, tail + layout.u20_offset).ok_or_else(unreadable)?;
    let stored_position =
        byte_at(job_centre, tail + layout.league_position_offset).ok_or_else(unreadable)?;
    let flag = byte_at(job_centre, tail + layout.flag_offset).ok_or_else(unreadable)?;
    Ok(StoredVacancy {
        team_id: (stored_team != 0 && stored_team != MISSING_REFERENCE).then_some(stored_team),
        role,
        advertised_date,
        advertised_slot,
        date_12,
        competition_id: (i64::from(stored_competition) != layout.no_competition)
            .then_some(u32::from(stored_competition)),
        u20,
        // A stored zero is the record saying it holds no position, not a position of zero.
        league_position: (stored_position != 0).then_some(u32::from(stored_position)),
        flag,
    })
}

/// What the join pass counted, for the report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Counts {
    teams_resolved: u32,
    with_league_position: u32,
    flagged: u32,
    on_or_before_clock: u32,
}

/// Every row, with its club and competition joined.
///
/// A team is looked up in the club index's team map rather than in the index itself: a vacancy
/// names a team, and the club is whichever one fields it. The competition id is the record's
/// own, so the name map supplies a name and nothing else.
fn build_rows(
    stored: &[StoredVacancy],
    clubs: &ClubIndex,
    competition_names: Option<&HashMap<u32, String>>,
    clock: Option<Date>,
) -> (Vec<JobVacancy>, Counts) {
    let mut counts = Counts::default();
    let mut vacancies = Vec::with_capacity(stored.len());
    for record in stored {
        let team_club = record
            .team_id
            .and_then(|team_id| clubs.team_to_club.get(&team_id).copied());
        let club_name =
            team_club.and_then(|(club_uid, _)| clubs.club(club_uid).map(|club| club.name.clone()));
        if team_club.is_some() {
            counts.teams_resolved += 1;
        }
        let competition_name = record.competition_id.and_then(|competition_id| {
            competition_names.and_then(|names| names.get(&competition_id).cloned())
        });
        if record.league_position.is_some() {
            counts.with_league_position += 1;
        }
        if record.flag != 0 {
            counts.flagged += 1;
        }
        if let (Some(advertised), Some(clock)) = (record.advertised_date, clock)
            && advertised <= clock
        {
            counts.on_or_before_clock += 1;
        }
        vacancies.push(JobVacancy {
            team_id: record.team_id,
            club_uid: team_club.map(|(club_uid, _)| club_uid),
            club_name,
            team_slot: team_club.map(|(_, team_slot)| team_slot),
            advertised_date: record.advertised_date,
            competition_id: record.competition_id,
            competition_name,
            league_position: record.league_position,
            unknown: Unknown {
                role: record.role,
                advertised_slot: record.advertised_slot,
                date_12: record.date_12,
                u20: record.u20,
                b24: record.flag,
            },
        });
    }
    (vacancies, counts)
}

/// Read the job vacancies of one open save.
pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<JobVacancyTable> {
    let layout = job_centre_layout_for(session.info)?;
    let started = Instant::now();
    let job_centre = session.container.section(JOB_CENTRE_SECTION)?;
    let section_ms = started.elapsed().as_secs_f64() * 1000.0;
    let walk_started = Instant::now();
    let starts = record_starts(&job_centre, layout)?;
    let mut stored = Vec::with_capacity(starts.len());
    for record_offset in starts {
        stored.push(decode_record(&job_centre, record_offset, layout)?);
    }
    let walk_ms = walk_started.elapsed().as_secs_f64() * 1000.0;
    let clubs_started = Instant::now();
    let clubs = &session.clubs()?.index;
    let clubs_ms = clubs_started.elapsed().as_secs_f64() * 1000.0;
    // The club index hands out a club name and a team slot on every row, so it is read through
    // the reader that enforces its own checks. The competition names are read only with a name
    // map, because without one every competition_name is null anyway and the id-pair pass that
    // resolves them is never paid for.
    let names_started = Instant::now();
    let competition_names = if session.competition_names().is_some() {
        let stages = session.stages()?;
        competitions::names_by_competition(session, stages)?
    } else {
        None
    };
    let names_ms = names_started.elapsed().as_secs_f64() * 1000.0;
    let (vacancies, counts) = build_rows(
        &stored,
        clubs,
        competition_names.as_ref(),
        session.info.game_date,
    );
    Ok(JobVacancyTable {
        records: stored.len() as u32,
        vacancies,
        teams_resolved: counts.teams_resolved,
        with_league_position: counts.with_league_position,
        flagged: counts.flagged,
        on_or_before_clock: session.info.game_date.map(|_| counts.on_or_before_clock),
        section_ms,
        walk_ms,
        clubs_ms,
        names_ms,
    })
}

/// Read the job vacancies of a save from its container, without a shared session.
pub fn read(container: &Container, info: &SaveInfo) -> Result<JobVacancyTable> {
    read_from(&ReadSession::with_rules(container, info, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clubs::{Club, Team};

    fn layout() -> &'static JobCentreLayout {
        &fm27::JOB_CENTRE
    }

    /// One record: the layout's fixed bytes, its id count, then that many placeholder ids.
    fn record(id_count: u8) -> Vec<u8> {
        let layout = layout();
        let mut bytes =
            vec![0u8; (layout.record_bytes + layout.id_bytes * i64::from(id_count)) as usize];
        bytes[..layout.tag.len()].copy_from_slice(layout.tag);
        bytes[layout.id_count_offset as usize] = id_count;
        bytes
    }

    /// A section: the header with its record count, then the records back to back.
    fn section(records: &[Vec<u8>]) -> Vec<u8> {
        let layout = layout();
        let mut bytes = vec![0u8; layout.records_offset as usize];
        let count_at = layout.count_offset as usize;
        bytes[count_at..count_at + 4].copy_from_slice(&(records.len() as u32).to_le_bytes());
        for record in records {
            bytes.extend_from_slice(record);
        }
        bytes
    }

    /// A stored date: the day of the year, the time-of-day slot above it, then the year.
    fn set_date(bytes: &mut [u8], at: i64, year: u16, day_of_year: u16, slot: u16) {
        let at = at as usize;
        let packed = (slot << 9) | day_of_year;
        bytes[at..at + 2].copy_from_slice(&packed.to_le_bytes());
        bytes[at + 2..at + 4].copy_from_slice(&year.to_le_bytes());
    }

    fn club(uid: u32, name: &str, teams: &[(u32, u32)]) -> Club {
        Club {
            uid,
            name: name.to_string(),
            short_name: name.to_string(),
            nation_id: None,
            fa_nation_id: 0,
            city_id: None,
            teams: teams
                .iter()
                .map(|&(team_id, slot)| Team {
                    team_id,
                    slot,
                    club_uid: uid,
                    is_affiliate: false,
                })
                .collect(),
            parent_club_uid: None,
            parent_club_name: None,
            reputation: None,
            last_league_position: None,
            unique_id: None,
            gender: None,
        }
    }

    #[test]
    fn the_walk_sizes_each_record_by_its_id_count_and_ends_on_the_last_byte() {
        let job_centre = section(&[record(0), record(2), record(1)]);
        let records_offset = layout().records_offset;
        let step = layout().record_bytes;
        let ids = layout().id_bytes;
        assert_eq!(
            record_starts(&job_centre, layout()).unwrap(),
            [
                records_offset,
                records_offset + step,
                records_offset + step * 2 + ids * 2
            ]
        );

        // One byte past the last record: the records do not end where the section does.
        let mut longer = job_centre.clone();
        longer.push(0);
        assert!(record_starts(&longer, layout()).is_err());

        // A count that skips a whole record is the shift the identity exists to catch: the walk
        // would return two records and stop a record short of the end.
        let mut shifted = job_centre.clone();
        let count_at = layout().count_offset as usize;
        shifted[count_at..count_at + 4].copy_from_slice(&2u32.to_le_bytes());
        assert!(record_starts(&shifted, layout()).is_err());

        // A header that claims records the section cannot hold at all.
        let mut overfull = job_centre.clone();
        overfull[count_at..count_at + 4].copy_from_slice(&9u32.to_le_bytes());
        assert!(record_starts(&overfull, layout()).is_err());

        // A section too short to hold its own header.
        let truncated = job_centre[..layout().records_offset as usize - 1].to_vec();
        assert!(record_starts(&truncated, layout()).is_err());
    }

    #[test]
    fn fields_after_the_id_list_move_with_it_and_the_advertised_date_is_decoded() {
        let mut bytes = record(3);
        let team_at = layout().team_id_offset;
        bytes[team_at as usize..team_at as usize + 4].copy_from_slice(&40908u32.to_le_bytes());
        bytes[layout().role_offset as usize] = 12;
        // 6 July 2026 is day 187, stored with time slot 13.
        set_date(&mut bytes, layout().advertised_offset, 2026, 187, 13);
        let date_12_at = layout().date_12_offset;
        bytes[date_12_at as usize..date_12_at as usize + 4]
            .copy_from_slice(&132_782_789u32.to_le_bytes());
        // The fields past the id count sit three ids further on than in a record with none.
        let tail = layout().id_bytes * 3;
        let competition_at = (tail + layout().competition_offset) as usize;
        bytes[competition_at..competition_at + 2].copy_from_slice(&2271u16.to_le_bytes());
        let u20_at = (tail + layout().u20_offset) as usize;
        bytes[u20_at..u20_at + 2].copy_from_slice(&1u16.to_le_bytes());
        bytes[(tail + layout().league_position_offset) as usize] = 5;
        bytes[(tail + layout().flag_offset) as usize] = 1;

        let decoded = decode_record(&bytes, 0, layout()).unwrap();
        assert_eq!(
            decoded,
            StoredVacancy {
                team_id: Some(40908),
                role: 12,
                advertised_date: decode_date(&bytes, layout().advertised_offset as u64),
                advertised_slot: 13,
                date_12: 132_782_789,
                competition_id: Some(2271),
                u20: 1,
                league_position: Some(5),
                flag: 1,
            }
        );
        // The advertised date is the day of the year, not the packed word: 2026-07-06.
        assert_eq!(decoded.advertised_date.unwrap().to_string(), "2026-07-06");
    }

    #[test]
    fn a_no_team_word_a_missing_competition_and_a_zero_position_all_ship_as_null() {
        let mut bytes = record(0);
        let no_team_at = layout().team_id_offset as usize;
        bytes[no_team_at..no_team_at + 4].copy_from_slice(&MISSING_REFERENCE.to_le_bytes());
        let competition_at = layout().competition_offset as usize;
        let no_competition = layout().no_competition as u16;
        bytes[competition_at..competition_at + 2].copy_from_slice(&no_competition.to_le_bytes());
        // The null date: no year, so it does not decode and ships as null with its slot.
        let decoded = decode_record(&bytes, 0, layout()).unwrap();
        assert_eq!(decoded.team_id, None);
        assert_eq!(decoded.competition_id, None);
        assert_eq!(decoded.league_position, None);
        assert_eq!(decoded.advertised_date, None);
        assert_eq!(decoded.advertised_slot, 0);

        // The same for a stored team id of zero, which also names no team.
        let mut zero_team = record(0);
        zero_team[no_team_at..no_team_at + 4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            decode_record(&zero_team, 0, layout()).unwrap().team_id,
            None
        );
    }

    #[test]
    fn a_row_joins_its_team_to_a_club_and_carries_every_unknown_key() {
        let clubs = ClubIndex::for_tests(vec![
            club(339, "Club de Regatas Vasco da Gama", &[(40908, 1)]),
            club(728, "Tottenham Hotspur", &[(41294, 2)]),
        ]);
        let stored = [
            StoredVacancy {
                team_id: Some(40908),
                role: 12,
                advertised_date: Some(Date {
                    year: 2026,
                    month: 7,
                    day: 6,
                }),
                advertised_slot: 13,
                date_12: 132_782_789,
                competition_id: Some(2271),
                u20: 1,
                league_position: Some(5),
                flag: 0,
            },
            // A team no club lists, a stored zero position and an unnamed competition.
            StoredVacancy {
                team_id: Some(999),
                role: 26,
                advertised_date: None,
                advertised_slot: 13,
                date_12: 132_782_789,
                competition_id: Some(5462),
                u20: 28,
                league_position: None,
                flag: 1,
            },
        ];
        let (rows, counts) = build_rows(&stored, &clubs, None, None);
        assert_eq!(
            rows[0].json_line(),
            r#"{"team_id":40908,"club_uid":339,"club_name":"Club de Regatas Vasco da Gama","team_slot":1,"advertised_date":"2026-07-06","competition_id":2271,"competition_name":null,"league_position":5,"unknown":{"role":12,"advertised_slot":13,"date_12":132782789,"u20":1,"b24":0}}"#
        );
        assert_eq!(
            rows[1].json_line(),
            r#"{"team_id":999,"club_uid":null,"club_name":null,"team_slot":null,"advertised_date":null,"competition_id":5462,"competition_name":null,"league_position":null,"unknown":{"role":26,"advertised_slot":13,"date_12":132782789,"u20":28,"b24":1}}"#
        );
        assert_eq!(
            counts,
            Counts {
                teams_resolved: 1,
                with_league_position: 1,
                flagged: 1,
                on_or_before_clock: 0,
            }
        );
    }

    #[test]
    fn a_name_map_names_a_competition_and_the_clock_counts_the_dates_before_it() {
        let clubs = ClubIndex::for_tests(vec![club(992, "AFC Ajax", &[(817, 0)])]);
        let named: HashMap<u32, String> =
            [(20u32, String::from("Eredivisie"))].into_iter().collect();
        let stored = StoredVacancy {
            team_id: Some(817),
            role: 22,
            advertised_date: Some(Date {
                year: 2026,
                month: 7,
                day: 6,
            }),
            advertised_slot: 13,
            date_12: 132_782_789,
            competition_id: Some(20),
            u20: 165,
            league_position: Some(2),
            flag: 0,
        };
        // The subscription uses the map only where the record names a competition it holds.
        let (rows, _) = build_rows(
            std::slice::from_ref(&stored),
            &clubs,
            Some(&named),
            Some(Date {
                year: 2026,
                month: 7,
                day: 5,
            }),
        );
        assert_eq!(rows[0].competition_name.as_deref(), Some("Eredivisie"));
        // Advertised a day after the clock: not yet counted, and nothing else changes.
        assert_eq!(
            rows[0].json_line(),
            r#"{"team_id":817,"club_uid":992,"club_name":"AFC Ajax","team_slot":0,"advertised_date":"2026-07-06","competition_id":20,"competition_name":"Eredivisie","league_position":2,"unknown":{"role":22,"advertised_slot":13,"date_12":132782789,"u20":165,"b24":0}}"#
        );
        let (_, counts) = build_rows(
            std::slice::from_ref(&stored),
            &clubs,
            Some(&named),
            Some(Date {
                year: 2026,
                month: 7,
                day: 6,
            }),
        );
        assert_eq!(counts.on_or_before_clock, 1);
        // No clock means the reference cannot judge the date at all.
        let (_, counts) = build_rows(std::slice::from_ref(&stored), &clubs, Some(&named), None);
        assert_eq!(counts.on_or_before_clock, 0);
    }
}
