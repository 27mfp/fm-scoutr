//! The club index, the `clubs` table, and the team-to-club join every other reader needs.
//!
//! Ported from `fmsave`'s `readers/clubs.py`, quirks included. Three scans build one index:
//!
//! - the **record scan** finds club records by a four-byte anchor and validates their fixed
//!   header; it cannot see the first club of the file, or a club with no main nation;
//! - the **counted table** frames every club record exactly, from a count and a walk over
//!   each variable-length row, and only there is a club with no main nation admitted;
//! - the **status walk** finds each club's reputation and last league position by searching
//!   for the club's stored uid pair, in club index order, so it never walks the table.
//!
//! A club's teams are read from its own record: the club's stored team ids in slot order,
//! then the teams of the affiliate clubs it controls, which follow its own slots. That is
//! the join `players.rs` uses to turn a player's registered team into a club.
//!
//! A club record also holds the staff lists that follow its own team ids, so the index keeps
//! every record's byte span and where its own teams end. That is the one window in which a
//! club's staff may be named, and it costs nothing to keep: the span and the team-list end are
//! already computed here, and finding them again in `staff.rs` would mean a second scan of a
//! 232 MB section.
//!
//! Two pieces of the reference index are deliberately not ported yet, because nothing in
//! this crate joins on them: the stub-team ids (fixture joins) and the omitted-row reasons
//! (club checks). They cost a full-buffer scan each and carry no field of their own.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::json::push_json_string;
use crate::layouts::{
    ClubRecordLayout, ClubStatusLayout, ClubTableLayout, RecordStep, TeamListLayout, fm26, fm27,
};
use crate::scan::{MISSING_REFERENCE, for_each_match};

/// A small save is a fragment: it may legitimately have no counted club table, and its club
/// records are then whatever the anchor scan finds. At this size and above, a missing table
/// means the layout does not fit the build, which is an error rather than a thinner answer.
const FULL_SAVE_MINIMUM_GAME_DB_BYTES: usize = 16 * 1024 * 1024;

/// The bytes of a table row's footer: stored ordinal, uid, then one unused word.
const TABLE_FOOTER_BYTES: i64 = 12;

fn byte_at(buf: &[u8], at: i64) -> Option<u8> {
    usize::try_from(at).ok().and_then(|at| buf.get(at)).copied()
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

/// The first offset in `[from, end)` where `needle` starts, as `bytes.find` reports it.
fn find_bytes(buf: &[u8], needle: &[u8], from: usize, end: usize) -> Option<usize> {
    let mut found = None;
    for_each_match(buf, needle, from, end.min(buf.len()), &mut |at| {
        found = Some(at);
        false
    });
    found
}

/// The layouts the club reader uses for one game edition.
#[derive(Debug, Clone, Copy)]
pub struct ClubLayouts {
    pub records: &'static ClubRecordLayout,
    pub team_lists: &'static TeamListLayout,
    pub statuses: &'static ClubStatusLayout,
    pub table: &'static ClubTableLayout,
}

/// The club layouts of a game edition, or None for an edition this reader does not carry.
pub fn club_layouts(major: u16) -> Option<ClubLayouts> {
    match major {
        26 => Some(ClubLayouts {
            records: &fm26::CLUB_RECORDS,
            team_lists: &fm26::TEAM_LISTS,
            statuses: &fm26::CLUB_STATUSES,
            table: &fm26::CLUB_TABLE,
        }),
        27 => Some(ClubLayouts {
            records: &fm27::CLUB_RECORDS,
            team_lists: &fm27::TEAM_LISTS,
            statuses: &fm27::CLUB_STATUSES,
            table: &fm27::CLUB_TABLE,
        }),
        _ => None,
    }
}

/// One team in a club's team list: the club's own stored slots in order, then the teams of
/// the affiliate clubs it controls, in the order they were listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Team {
    pub team_id: u32,
    pub slot: u32,
    /// The club whose record stores this team: the listing club for its own teams, and the
    /// affiliate club itself for an affiliate team.
    pub club_uid: u32,
    pub is_affiliate: bool,
}

/// One club of the save's game database.
#[derive(Debug, Clone)]
pub struct Club {
    pub uid: u32,
    pub name: String,
    pub short_name: String,
    pub nation_id: Option<u32>,
    pub fa_nation_id: u32,
    pub city_id: Option<u32>,
    pub teams: Vec<Team>,
    pub parent_club_uid: Option<u32>,
    pub parent_club_name: Option<String>,
    pub reputation: Option<u32>,
    pub last_league_position: Option<u32>,
    pub unique_id: Option<u32>,
    /// The stored gender code, or None when no team list parsed.
    pub gender: Option<u32>,
}

impl Club {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Club`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(256);
        out.push_str("{\"uid\":");
        out.push_str(&self.uid.to_string());
        out.push_str(",\"name\":");
        push_json_string(&mut out, &self.name);
        out.push_str(",\"short_name\":");
        push_json_string(&mut out, &self.short_name);
        push_option_number(&mut out, "nation_id", self.nation_id);
        push_option_number(&mut out, "fa_nation_id", Some(self.fa_nation_id));
        push_option_number(&mut out, "city_id", self.city_id.map(u32::from));
        out.push_str(",\"teams\":[");
        for (index, team) in self.teams.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str("{\"team_id\":");
            out.push_str(&team.team_id.to_string());
            out.push_str(",\"slot\":");
            out.push_str(&team.slot.to_string());
            out.push_str(",\"club_uid\":");
            out.push_str(&team.club_uid.to_string());
            out.push_str(",\"is_affiliate\":");
            out.push_str(if team.is_affiliate { "true" } else { "false" });
            out.push('}');
        }
        out.push(']');
        push_option_number(
            &mut out,
            "parent_club_uid",
            self.parent_club_uid.map(u32::from),
        );
        out.push_str(",\"parent_club_name\":");
        match &self.parent_club_name {
            Some(name) => push_json_string(&mut out, name),
            None => out.push_str("null"),
        }
        push_option_number(&mut out, "reputation", self.reputation.map(u32::from));
        push_option_number(
            &mut out,
            "last_league_position",
            self.last_league_position.map(u32::from),
        );
        push_option_number(&mut out, "unique_id", self.unique_id.map(u32::from));
        // A coded value exports as its label and the raw code beside it, both or neither.
        out.push_str(",\"gender\":");
        match self.gender {
            Some(code) => push_json_string(&mut out, gender_label(code)),
            None => out.push_str("null"),
        }
        push_option_number(&mut out, "gender_code", self.gender.map(u32::from));
        out.push('}');
        out
    }
}

/// The label `fmsave`'s `ClubGender` gives a stored code: its member name, lowercased.
fn gender_label(code: u32) -> &'static str {
    match code {
        0 => "men",
        1 => "women",
        _ => "unknown",
    }
}

/// Every club of one save, with the lookups other readers join through.
pub struct ClubIndex {
    /// Every accepted club, in ascending club index.
    pub clubs: Vec<Club>,
    /// Club uid to its position in `clubs`.
    club_by_uid: HashMap<u32, usize>,
    /// Club index to club uid. Index 0 is valid.
    uid_by_club_index: HashMap<u32, u32>,
    /// Team id to (club uid, slot) of the club record that stores it.
    pub team_to_club: HashMap<u32, (u32, u32)>,
    /// Team id to (controlling club uid, slot in that club's list) for the teams another
    /// club controls.
    pub affiliate_team_to_club: HashMap<u32, (u32, u32)>,
    /// The byte range of each accepted record and where its own team ids end, in record
    /// (file) order, which is not the club index order `clubs` comes in.
    pub record_spans: Vec<ClubSpan>,
}

/// Where one club record starts and ends, and where its own team ids end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClubSpan {
    pub club_uid: u32,
    pub record_start: i64,
    /// One past the record's last byte: the next record's start, or where the scan stopped
    /// for the last record.
    pub record_end: i64,
    /// The offset of the affiliated-team count byte, just past the club's own team ids; None
    /// when no team list parsed.
    pub team_list_end: Option<i64>,
}

impl ClubIndex {
    /// The club with this uid, if the save holds it.
    pub fn club(&self, uid: u32) -> Option<&Club> {
        self.club_by_uid.get(&uid).map(|&at| &self.clubs[at])
    }

    /// The uid of the club holding this save-local club index, if any club does.
    pub fn club_uid_by_index(&self, index: u32) -> Option<u32> {
        self.uid_by_club_index.get(&index).copied()
    }
}

#[cfg(test)]
impl ClubIndex {
    /// An index holding these clubs, with club index equal to position and each club's own
    /// teams mapped to it, for tests of the joins that go through an index.
    pub(crate) fn for_tests(clubs: Vec<Club>) -> Self {
        let mut club_by_uid = HashMap::new();
        let mut uid_by_club_index = HashMap::new();
        let mut team_to_club = HashMap::new();
        for (at, club) in clubs.iter().enumerate() {
            club_by_uid.insert(club.uid, at);
            uid_by_club_index.insert(at as u32, club.uid);
            for team in &club.teams {
                team_to_club.insert(team.team_id, (club.uid, team.slot));
            }
        }
        ClubIndex {
            clubs,
            club_by_uid,
            uid_by_club_index,
            team_to_club,
            affiliate_team_to_club: HashMap::new(),
            // A synthetic club has no stored record, so it has no span to lend out.
            record_spans: Vec::new(),
        }
    }
}

/// One accepted club record, before its teams and status are attached.
struct ClubRecord {
    record_start: i64,
    club_index: u32,
    uid: u32,
    nation_id: Option<u32>,
    fa_nation_id: u32,
    city_id: Option<u32>,
    name: String,
    short_name: String,
    /// Where the counted table puts the header closing this club's object, when it bound it.
    closing_header_at: Option<i64>,
    /// Where the counted table puts this club's team-count bytes, when it bound it.
    team_counts_start: Option<i64>,
}

/// One club record's own team ids, then the ids of the teams it lists as affiliates.
struct TeamList {
    team_ids: Vec<u32>,
    affiliate_team_ids: Vec<u32>,
    /// Where the affiliated-team count byte sits, just past the club's own team ids; None
    /// when no team list parsed. A club's staff lists follow it, so it marks the end of the
    /// club's own team data rather than being a field of its own.
    affiliate_count_offset: Option<i64>,
    gender: Option<u32>,
}

impl TeamList {
    const EMPTY: TeamList = TeamList {
        team_ids: Vec::new(),
        affiliate_team_ids: Vec::new(),
        affiliate_count_offset: None,
        gender: None,
    };
}

/// The club index of one save, with what each stage of building it cost.
pub struct IndexRead {
    pub index: ClubIndex,
    pub scan_ms: f64,
    pub bind_ms: f64,
    pub statuses_ms: f64,
    pub total_ms: f64,
}

/// The clubs table of one save: every club, and the join the other readers need.
pub struct ClubTable {
    pub read: IndexRead,
    pub section_ms: f64,
}

impl ClubTable {
    pub fn json_lines(&self) -> Vec<String> {
        self.read.json_lines()
    }

    pub fn summary(&self) -> String {
        self.read.summary(self.section_ms)
    }
}

impl IndexRead {
    /// Every club's JSON line, in club index order.
    pub fn json_lines(&self) -> Vec<String> {
        self.index.clubs.iter().map(Club::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub(crate) fn summary(&self, section_ms: f64) -> String {
        let clubs = &self.index.clubs;
        let teams: usize = clubs.iter().map(|club| club.teams.len()).sum();
        let reputations = clubs
            .iter()
            .filter(|club| club.reputation.is_some())
            .count();
        format!(
            "{} clubs ({} teams, {} with reputation) in {:.1} ms: records {:.1} ms, \
             counted table {:.1} ms, statuses {:.1} ms (game_db section {:.1} ms)",
            clubs.len(),
            teams,
            reputations,
            self.total_ms,
            self.scan_ms,
            self.bind_ms,
            self.statuses_ms,
            section_ms,
        )
    }
}

/// Read the clubs table of one save.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<ClubTable> {
    let layouts = club_layouts_for(info)?;
    let started = Instant::now();
    let game_db = container.section("game_db")?;
    let section_ms = started.elapsed().as_secs_f64() * 1000.0;
    let read = read_index(&game_db, &layouts)?;
    Ok(ClubTable { read, section_ms })
}

/// The club layouts of the save's game, or the error `fm` reports when it carries none.
pub fn club_layouts_for(info: &SaveInfo) -> Result<ClubLayouts> {
    let mut layouts = info
        .game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(club_layouts)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no club layouts for",
                info.game
            ))
        })?;
    if let Some(table) = club_table_of_build(info) {
        layouts.table = table;
    }
    Ok(layouts)
}

/// The club table framing of one build, where it is not the edition's own registration.
///
/// 27.1.1 moved five bytes into the opaque finance block that closes a full-finance club row:
/// walked with 27.0.0's numbers the row lands five bytes short of its footer, which the counted
/// table reports as framing that does not fit. Everything else in the row, and every other
/// registration of that build, is 27.0.0's.
/// The same walk closes all 22,362 counted rows on 27.2.0 and all 32,628 on 27.2.1.
fn club_table_of_build(info: &SaveInfo) -> Option<&'static ClubTableLayout> {
    (info.game == "FM27" && (info.build == "27.1.1+2511875" || info.measured_272_read_game_db()))
        .then_some(&fm27::CLUB_TABLE_27_1_1)
}

/// Build the club index of one decompressed `game_db`, timing each stage.
pub fn read_index(game_db: &[u8], layouts: &ClubLayouts) -> Result<IndexRead> {
    let index_started = Instant::now();
    let started = Instant::now();
    let (mut records, scan_end) = scan_club_records(game_db, layouts.records);
    let scan_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    records = bind_club_table(game_db, records, layouts)?;
    let bind_ms = started.elapsed().as_secs_f64() * 1000.0;

    if records.is_empty() {
        return Err(layout_mismatch("no club records found"));
    }
    reject_repeated_club_keys(&records)?;
    // A record the counted table bound ends at its own footer; an unbound one ends where the
    // next record starts, or where the scan stopped for the last.
    let mut record_ends: Vec<i64> = records[1..]
        .iter()
        .map(|record| record.record_start)
        .collect();
    record_ends.push(scan_end);
    for (record, end) in records.iter().zip(record_ends.iter_mut()) {
        if let Some(closing) = record.closing_header_at {
            *end = closing;
        }
    }
    let team_lists: Vec<TeamList> = records
        .iter()
        .zip(record_ends.iter())
        .map(|(record, &end)| {
            read_team_list(
                game_db,
                record.record_start,
                end,
                layouts.team_lists,
                record.team_counts_start,
            )
        })
        .collect();
    let teams_by_record: Vec<Vec<Team>> = records
        .iter()
        .zip(team_lists.iter())
        .map(|(record, team_list)| teams_in_slot_order(record.uid, &team_list.team_ids))
        .collect();
    // One span per accepted record, in file order. A reader that works inside a club's own
    // record (the staff lists) needs the range and where the team data ends; both are already
    // known here, and recomputing them elsewhere would mean a second pass of the section.
    let record_spans: Vec<ClubSpan> = records
        .iter()
        .zip(record_ends.iter())
        .zip(team_lists.iter())
        .map(|((record, &record_end), team_list)| ClubSpan {
            club_uid: record.uid,
            record_start: record.record_start,
            record_end,
            team_list_end: team_list.affiliate_count_offset,
        })
        .collect();
    let team_to_club = map_teams_to_clubs(&records, &teams_by_record)?;
    let affiliates = link_affiliate_teams(&records, &team_lists, &teams_by_record, &team_to_club);

    let mut index_order: Vec<usize> = (0..records.len()).collect();
    index_order.sort_by_key(|&position| records[position].club_index);
    let started = Instant::now();
    let statuses = read_statuses(
        game_db,
        &index_order
            .iter()
            .map(|&position| &records[position])
            .collect::<Vec<_>>(),
        layouts.statuses,
    );
    let statuses_ms = started.elapsed().as_secs_f64() * 1000.0;
    let unique_ids = footer_unique_ids(game_db, &records, &record_ends, layouts.records);
    // A club's parent is any other club's uid, so its name comes from every record rather
    // than from the clubs built so far, which are only the ones ahead of this one.
    let name_by_uid: HashMap<u32, &str> = records
        .iter()
        .map(|record| (record.uid, record.name.as_str()))
        .collect();

    let mut clubs = Vec::with_capacity(records.len());
    let mut uid_by_club_index = HashMap::with_capacity(records.len());
    let mut club_by_uid = HashMap::with_capacity(records.len());
    for (&position, &(reputation, last_league_position)) in index_order.iter().zip(statuses.iter())
    {
        let record = &records[position];
        let parent_club_uid = affiliates.parent_by_club_uid.get(&record.uid).copied();
        let mut teams = teams_by_record[position].clone();
        teams.extend(affiliates.teams_by_record[position].iter().copied());
        let club = Club {
            uid: record.uid,
            name: record.name.clone(),
            short_name: record.short_name.clone(),
            nation_id: record.nation_id,
            fa_nation_id: record.fa_nation_id,
            city_id: record.city_id,
            teams,
            parent_club_uid,
            parent_club_name: parent_club_uid
                .and_then(|uid| name_by_uid.get(&uid).map(|name| (*name).to_owned())),
            reputation,
            last_league_position,
            unique_id: unique_ids[position],
            gender: team_lists[position].gender,
        };
        uid_by_club_index.insert(record.club_index, record.uid);
        club_by_uid.insert(record.uid, clubs.len());
        clubs.push(club);
    }
    Ok(IndexRead {
        index: ClubIndex {
            clubs,
            club_by_uid,
            uid_by_club_index,
            team_to_club,
            affiliate_team_to_club: affiliates.team_to_club,
            record_spans,
        },
        scan_ms,
        bind_ms,
        statuses_ms,
        total_ms: index_started.elapsed().as_secs_f64() * 1000.0,
    })
}

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("game_db: {message}"))
}

/// The club records the anchor scan accepts, in file order, and the offset that ends the last.
///
/// The scan stops at the first accepted record followed by a gap of `stop_gap_bytes` with no
/// anchor, which is how the reference keeps a match far inside the database from being taken
/// for a club; the scan therefore never reaches the end of a real save.
fn scan_club_records(game_db: &[u8], layout: &ClubRecordLayout) -> (Vec<ClubRecord>, i64) {
    let buffer_length = game_db.len() as i64;
    let header_bytes = [
        layout.club_index_offset,
        layout.uid_offset,
        layout.uid_copy_offset,
        layout.nation_offset,
        layout.fa_nation_offset,
        layout.nation_copy_offset,
        layout.city_offset,
        layout.long_name_offset,
    ]
    .into_iter()
    .max()
    .unwrap_or(0)
        + 4;
    let mut records: Vec<ClubRecord> = Vec::new();
    let mut last_accepted_start = 0i64;
    // The reference starts its first search at the anchor offset, not at zero.
    let mut hit = find_bytes(
        game_db,
        layout.anchor,
        layout.anchor_offset as usize,
        game_db.len(),
    );
    while let Some(anchor_hit) = hit {
        let record_start = anchor_hit as i64 - layout.anchor_offset;
        if !records.is_empty() && record_start - last_accepted_start >= layout.stop_gap_bytes {
            break;
        }
        let zero_at = record_start + layout.zero_byte_offset;
        if record_start + header_bytes <= buffer_length
            && byte_at(game_db, zero_at) == Some(0)
            && let Some(record) =
                accepted_record(game_db, record_start, layout, buffer_length, None, false)
        {
            records.push(record);
            last_accepted_start = record_start;
        }
        hit = find_bytes(game_db, layout.anchor, anchor_hit + 1, game_db.len());
    }
    if records.is_empty() {
        return (records, buffer_length);
    }
    (
        records,
        (last_accepted_start + layout.stop_gap_bytes).min(buffer_length),
    )
}

/// Check one candidate whose fixed header lies inside the buffer; None when it fails.
///
/// `identity` is the club index and uid the counted table established for this row. With
/// `allow_missing_main_nation`, a record whose main nation is the missing-reference value is
/// accepted with no nation, as the game stores some school, university and amateur clubs;
/// its other two nation references must still be in range and its uid must equal its copy.
fn accepted_record(
    game_db: &[u8],
    record_start: i64,
    layout: &ClubRecordLayout,
    buffer_length: i64,
    identity: Option<(u32, u32)>,
    allow_missing_main_nation: bool,
) -> Option<ClubRecord> {
    let (lowest_nation_id, highest_nation_id) = layout.nation_id_range;
    let stored_nation_id = u32_at(game_db, record_start + layout.nation_offset)?;
    let main_nation_missing = allow_missing_main_nation && stored_nation_id == MISSING_REFERENCE;
    if !main_nation_missing
        && !(lowest_nation_id <= stored_nation_id as i64
            && (stored_nation_id as i64) <= highest_nation_id)
    {
        return None;
    }
    let additional_nation_id = u32_at(game_db, record_start + layout.nation_copy_offset)?;
    if !(lowest_nation_id <= additional_nation_id as i64
        && (additional_nation_id as i64) <= highest_nation_id)
    {
        return None;
    }
    let fa_nation_id = u32_at(game_db, record_start + layout.fa_nation_offset)?;
    if !(lowest_nation_id <= fa_nation_id as i64 && (fa_nation_id as i64) <= highest_nation_id) {
        return None;
    }
    let mut identity = identity;
    if identity.is_none() || main_nation_missing {
        let stored_uid = u32_at(game_db, record_start + layout.uid_offset)?;
        if u32_at(game_db, record_start + layout.uid_copy_offset)? != stored_uid {
            return None;
        }
        if identity.is_none() {
            let stored_club_index = u32_at(game_db, record_start + layout.club_index_offset)?;
            identity = Some((
                stored_club_index.wrapping_add(1),
                stored_uid.wrapping_add(1),
            ));
        }
    }
    let (club_index, uid) = identity?;
    let (name, short_name) = record_names(game_db, record_start, layout, buffer_length)?;
    let stored_city_id = u32_at(game_db, record_start + layout.city_offset)?;
    Some(ClubRecord {
        record_start,
        club_index,
        uid,
        nation_id: (stored_nation_id != MISSING_REFERENCE).then_some(stored_nation_id),
        fa_nation_id,
        city_id: (stored_city_id != MISSING_REFERENCE).then_some(stored_city_id),
        name,
        short_name,
        closing_header_at: None,
        team_counts_start: None,
    })
}

/// The long and short name of a record, each 1 to `max_name_bytes` bytes of UTF-8.
fn record_names(
    game_db: &[u8],
    record_start: i64,
    layout: &ClubRecordLayout,
    buffer_length: i64,
) -> Option<(String, String)> {
    let max_name_bytes = layout.max_name_bytes;
    let long_name_length_at = record_start + layout.long_name_offset;
    if long_name_length_at + 4 > buffer_length {
        return None;
    }
    let long_name_length = u32_at(game_db, long_name_length_at)? as i64;
    if !(1..=max_name_bytes).contains(&long_name_length) {
        return None;
    }
    let long_name_start = long_name_length_at + 4;
    let short_name_length_at = long_name_start + long_name_length;
    if short_name_length_at + 4 > buffer_length {
        return None;
    }
    let short_name_length = u32_at(game_db, short_name_length_at)? as i64;
    if !(1..=max_name_bytes).contains(&short_name_length) {
        return None;
    }
    let short_name_start = short_name_length_at + 4;
    let short_name_end = short_name_start + short_name_length;
    if short_name_end > buffer_length {
        return None;
    }
    let name = std::str::from_utf8(slice(game_db, long_name_start, short_name_length_at)?).ok()?;
    let short_name = std::str::from_utf8(slice(game_db, short_name_start, short_name_end)?).ok()?;
    Some((name.to_owned(), short_name.to_owned()))
}

fn slice(buf: &[u8], from: i64, to: i64) -> Option<&[u8]> {
    let from = usize::try_from(from).ok()?;
    let to = usize::try_from(to).ok()?;
    buf.get(from..to)
}

/// One club record's bounds, from walking its counted table row.
struct TableRecord {
    body_start: i64,
    footer_start: i64,
    unique_id: u32,
    team_counts_start: i64,
}

/// Walk `steps` from `position`; None when a step does not fit or an entry count is too big.
///
/// The club walk uses only the count width and the entry's lead and tail bytes: none of its
/// steps carries strings, and the reference's club walk ignores that field.
fn steps(data: &[u8], mut position: i64, steps: &[RecordStep], maximum: i64) -> Option<i64> {
    for step in steps {
        let mut count = 1i64;
        if step.count_bytes != 0 {
            let size = step.count_bytes;
            if position + size > data.len() as i64 {
                return None;
            }
            count = match size {
                1 => byte_at(data, position)? as i64,
                2 => u16_at(data, position)? as i64,
                4 => u32_at(data, position)? as i64,
                _ => return None,
            };
            position += size;
            if count > maximum {
                return None;
            }
        }
        position += count * (step.lead_bytes + step.tail_bytes);
        if position > data.len() as i64 {
            return None;
        }
    }
    Some(position)
}

/// Walk one club row and return its bounds, or None on invalid framing.
fn club_record(data: &[u8], body: i64, layout: &ClubTableLayout) -> Option<TableRecord> {
    if body < 0 || body >= data.len() as i64 {
        return None;
    }
    let kind = byte_at(data, body)? as i64;
    if kind != layout.ordinary_variant && kind != layout.extended_variant {
        return None;
    }
    let mut cursor = body + 1 + layout.prefix_bytes;
    if kind == layout.extended_variant {
        cursor += layout.extended_prefix_bytes;
    }
    for _ in 0..2 {
        if cursor + 4 > data.len() as i64 {
            return None;
        }
        let length = u32_at(data, cursor)? as i64;
        if length > layout.max_name_bytes {
            return None;
        }
        cursor += 4 + length;
        if cursor > data.len() as i64 {
            return None;
        }
    }
    let mut cursor = steps(data, cursor, layout.after_names, layout.max_entries)?;
    if cursor >= data.len() as i64 {
        return None;
    }
    let finance = byte_at(data, cursor)? as i64;
    cursor += 1;
    if finance == layout.base_finance_tag {
        cursor += layout.base_finance_bytes;
    } else if finance == layout.full_finance_tag {
        cursor = steps(data, cursor, layout.full_finance, layout.max_entries)?;
    } else if finance != layout.empty_finance_tag {
        return None;
    }
    if cursor > data.len() as i64 {
        return None;
    }
    let team_counts_start = cursor;
    let cursor = steps(data, cursor, layout.after_finance, layout.max_entries)?;
    if cursor + TABLE_FOOTER_BYTES > data.len() as i64 {
        return None;
    }
    Some(TableRecord {
        body_start: body,
        footer_start: cursor,
        unique_id: u32_at(data, cursor + 4)?,
        team_counts_start,
    })
}

/// Walk every counted club row, checking ordinal order and distinct database ids.
fn walk_club_table(data: &[u8], header: i64, layout: &ClubTableLayout) -> Option<Vec<TableRecord>> {
    if header < 0 || header + layout.header_bytes > data.len() as i64 {
        return None;
    }
    let count = u32_at(data, header)? as i64;
    if !(layout.count_range.0 <= count && count <= layout.count_range.1) {
        return None;
    }
    if byte_at(data, header + 4)? != 0 || count > data.len() as i64 / TABLE_FOOTER_BYTES {
        return None;
    }
    let mut cursor = header + layout.header_bytes;
    let mut rows = Vec::with_capacity(count as usize);
    let mut seen: HashSet<u32> = HashSet::new();
    for ordinal in 0..count {
        let row = club_record(data, cursor, layout)?;
        let stored = u32_at(data, row.footer_start)? as i64;
        if stored != ordinal
            || row.unique_id == 0
            || row.unique_id == MISSING_REFERENCE
            || !seen.insert(row.unique_id)
        {
            return None;
        }
        cursor = row.footer_start + TABLE_FOOTER_BYTES;
        rows.push(row);
    }
    Some(rows)
}

/// Authenticate the counted club table and take its records as the club list.
///
/// Every candidate header is a u32 count in the plausible range (or one whose footer is the
/// first scanned record), a zero word after it, a row whose body byte is the ordinary or
/// extended variant, and a nonzero database id. If more than one complete walk encloses the
/// scanned records, their exact row boundaries and identities must distinguish one walk.
/// A save too small to be a full database keeps the anchor scan when no header was found.
fn bind_club_table(
    game_db: &[u8],
    records: Vec<ClubRecord>,
    layouts: &ClubLayouts,
) -> Result<Vec<ClubRecord>> {
    let record_layout = layouts.records;
    let table_layout = layouts.table;
    let prefix_end = match records.first() {
        Some(first) => {
            first.record_start + record_layout.anchor_offset + record_layout.anchor.len() as i64
        }
        None => game_db.len() as i64,
    };
    let anchor_distance = record_layout.anchor_offset - record_layout.zero_byte_offset;
    let mut headers: Vec<i64> = Vec::new();
    let mut hit = find_bytes(game_db, record_layout.anchor, 0, prefix_end as usize);
    while let Some(anchor_hit) = hit {
        for extra in [0, table_layout.extended_prefix_bytes] {
            let body = anchor_hit as i64 - anchor_distance - extra;
            let head = body - table_layout.header_bytes;
            if head < 0
                || byte_at(game_db, head + 4) != Some(0)
                || byte_at(game_db, body)
                    != Some(if extra != 0 {
                        table_layout.extended_variant
                    } else {
                        table_layout.ordinary_variant
                    } as u8)
            {
                continue;
            }
            let Some(row) = club_record(game_db, body, table_layout) else {
                continue;
            };
            let Some(count) = u32_at(game_db, head) else {
                continue;
            };
            let count = count as i64;
            let plausible_count =
                table_layout.count_range.0 <= count && count <= table_layout.count_range.1;
            let closes_at_first_header = records
                .first()
                .is_some_and(|first| row.footer_start == first.record_start);
            if (plausible_count || closes_at_first_header)
                && row.unique_id != 0
                && row.unique_id != MISSING_REFERENCE
            {
                headers.push(head);
            }
        }
        hit = find_bytes(
            game_db,
            record_layout.anchor,
            anchor_hit + 1,
            prefix_end as usize,
        );
    }
    headers.sort_unstable();
    headers.dedup();

    if headers.is_empty() {
        if game_db.len() >= FULL_SAVE_MINIMUM_GAME_DB_BYTES {
            return Err(layout_mismatch(format!(
                "no complete club table was found (headers=0, walked=0, enclosing=0, scanned={})",
                records.len()
            )));
        }
        return Ok(records);
    }
    let rows = choose_club_table(
        headers.len(),
        headers
            .into_iter()
            .filter_map(|header| walk_club_table(game_db, header, table_layout)),
        &records,
        record_layout.zero_byte_offset,
    )?;

    let mut bounded = Vec::with_capacity(rows.len());
    for (ordinal, row) in rows.iter().enumerate() {
        let extra = if byte_at(game_db, row.body_start) == Some(table_layout.extended_variant as u8)
        {
            table_layout.extended_prefix_bytes
        } else {
            0
        };
        let start = row.body_start + extra - record_layout.zero_byte_offset;
        // A row after the first that only the extended framing explains, or that holds no
        // record anchor, is not a club this reader can name.
        if ordinal > 0 && extra != 0 {
            continue;
        }
        if ordinal > 0
            && !game_db
                .get((start + record_layout.anchor_offset).max(0) as usize..)
                .is_some_and(|tail| tail.starts_with(record_layout.anchor))
        {
            continue;
        }
        let uid = if ordinal == 0 {
            0
        } else {
            rows[ordinal - 1].unique_id + 1
        };
        let mut record = accepted_record(
            game_db,
            start,
            record_layout,
            row.footer_start,
            Some((ordinal as u32, uid)),
            ordinal != 0,
        );
        // A club with no main nation is admitted only when it also holds a team list.
        if let Some(candidate) = record.as_ref()
            && candidate.nation_id.is_none()
            && read_team_list(
                game_db,
                start,
                row.footer_start,
                layouts.team_lists,
                Some(row.team_counts_start),
            )
            .team_ids
            .is_empty()
        {
            record = None;
        }
        let Some(mut record) = record else {
            if ordinal == 0 {
                return Err(layout_mismatch("the initial club has invalid fields"));
            }
            continue;
        };
        record.record_start = if ordinal == 0 { row.body_start } else { start };
        record.closing_header_at = Some(row.footer_start);
        record.team_counts_start = Some(row.team_counts_start);
        bounded.push(record);
    }
    Ok(bounded)
}

/// A range alone cannot tell overlapping walks apart. An independently scanned ordinary
/// row starts at the *previous* footer; that footer stores its index and uid minus one.
fn choose_club_table(
    headers: usize,
    walks: impl Iterator<Item = Vec<TableRecord>>,
    records: &[ClubRecord],
    zero_byte_offset: i64,
) -> Result<Vec<TableRecord>> {
    let mut walked = 0;
    let mut tables = Vec::new();
    for rows in walks {
        walked += 1;
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            continue;
        };
        let end = last.footer_start + TABLE_FOOTER_BYTES;
        if records.iter().all(|record| {
            let at = record.record_start + zero_byte_offset;
            first.body_start <= at && at < end
        }) {
            tables.push(rows);
        }
    }

    // Preserve the established single-walk path; exact matching is a tie-breaker, not
    // a new requirement for all saves. Never rank by size, start offset or a partial match.
    let enclosing = tables.len();
    if enclosing > 1 {
        tables.retain(|rows| {
            !records.is_empty()
                && records.iter().all(|record| {
                    let i = record.club_index as usize;
                    i > 0
                        && rows.get(i).is_some_and(|row| {
                            row.body_start == record.record_start + zero_byte_offset
                                && rows[i - 1].footer_start == record.record_start
                                && rows[i - 1].unique_id.checked_add(1) == Some(record.uid)
                        })
                })
        });
    }
    if tables.len() == 1 {
        return Ok(tables.pop().expect("exactly one table"));
    }
    Err(layout_mismatch(format!(
        "club table framing is invalid or ambiguous (headers={headers}, walked={walked}, \
         enclosing={enclosing}, matching={}, scanned={})",
        tables.len(),
        records.len()
    )))
}

/// Reject a club uid or club index that two records claim.
fn reject_repeated_club_keys(records: &[ClubRecord]) -> Result<()> {
    let mut seen_uids: HashSet<u32> = HashSet::with_capacity(records.len());
    let mut seen_indexes: HashSet<u32> = HashSet::with_capacity(records.len());
    for record in records {
        if !seen_uids.insert(record.uid) {
            return Err(layout_mismatch(format!(
                "club uid {} appears in two club records",
                record.uid
            )));
        }
        if !seen_indexes.insert(record.club_index) {
            return Err(layout_mismatch(format!(
                "club index {} appears in two club records",
                record.club_index
            )));
        }
    }
    Ok(())
}

/// The database Unique ID of each record, in file order, read from the header after it.
///
/// As with people, the next object's header closes this club's object: its club index and
/// uid words hold this club's own stored club index and Unique ID. That header is the next
/// accepted record's when its club index follows on from this one, and otherwise the first
/// header the scan did not accept before it. The id counts only when the closing header's
/// club index is this club's, so a header the shape search misses gives None rather than a
/// neighbouring club's id.
fn footer_unique_ids(
    game_db: &[u8],
    records: &[ClubRecord],
    record_ends: &[i64],
    layout: &ClubRecordLayout,
) -> Vec<Option<u32>> {
    let buffer_length = game_db.len() as i64;
    let accepted_starts: HashSet<i64> = records.iter().map(|record| record.record_start).collect();
    let accepted_indexes: HashSet<u32> = records.iter().map(|record| record.club_index).collect();
    let mut unique_ids = Vec::with_capacity(records.len());
    for (position, (record, &record_end)) in records.iter().zip(record_ends.iter()).enumerate() {
        let mut closing_at = Some(record_end);
        let is_followed_on = records
            .get(position + 1)
            .is_some_and(|next| next.club_index == record.club_index.wrapping_add(1));
        if record.closing_header_at.is_none() && !is_followed_on {
            let unaccepted = unaccepted_record_starts(
                game_db,
                &accepted_starts,
                &accepted_indexes,
                record.record_start,
                record_end,
                layout,
            );
            closing_at = unaccepted.first().copied();
        }
        let unique_id = closing_at.and_then(|closing_at| {
            if closing_at + layout.uid_offset + 4 > buffer_length
                || u32_at(game_db, closing_at + layout.club_index_offset)? != record.club_index
            {
                return None;
            }
            u32_at(game_db, closing_at + layout.uid_offset)
        });
        unique_ids.push(unique_id);
    }
    unique_ids
}

/// The starts of the club records the scan did not accept, after `first_start` and before
/// `scan_end`, in file order.
///
/// These headers are told by shape alone: the zero byte, then a long and a short name, each
/// length-prefixed and 1 to `max_name_bytes` bytes. No nation, anchor or uid copy is checked,
/// since those are what the scan rejects these records for: clubs playing in another
/// nation's league, clubs with no nation, and clubs created during a career. A header naming
/// a club index an accepted record holds is not a record of its own.
fn unaccepted_record_starts(
    game_db: &[u8],
    accepted_starts: &HashSet<i64>,
    accepted_indexes: &HashSet<u32>,
    first_start: i64,
    scan_end: i64,
    layout: &ClubRecordLayout,
) -> Vec<i64> {
    let buffer_length = game_db.len() as i64;
    let long_name_offset = layout.long_name_offset;
    let zero_byte_offset = layout.zero_byte_offset;
    let search_end = (scan_end + long_name_offset + 4).min(buffer_length);
    let mut starts = Vec::new();
    // A stored name length of 1 to 255 bytes is a nonzero byte and three zero bytes. Two such
    // lengths cannot overlap, so walking a byte at a time visits each of them once.
    let mut at = first_start + 1 + long_name_offset;
    while at + 4 <= search_end {
        let is_name_length = byte_at(game_db, at) != Some(0)
            && byte_at(game_db, at + 1) == Some(0)
            && byte_at(game_db, at + 2) == Some(0)
            && byte_at(game_db, at + 3) == Some(0);
        if !is_name_length {
            at += 1;
            continue;
        }
        let record_start = at - long_name_offset;
        if record_start >= scan_end {
            break;
        }
        let stored_club_index = u32_at(game_db, record_start + layout.club_index_offset);
        if byte_at(game_db, record_start + zero_byte_offset) != Some(0)
            || accepted_starts.contains(&record_start)
            || stored_club_index
                .map(|index| accepted_indexes.contains(&index.wrapping_add(1)))
                .unwrap_or(false)
        {
            at += 1;
            continue;
        }
        if let Some((name, short_name)) = record_names(game_db, record_start, layout, buffer_length)
            && is_printable(&name)
            && is_printable(&short_name)
        {
            starts.push(record_start);
        }
        at += 1;
    }
    starts
}

/// Whether every character of `text` is printable in the sense Python's `str.isprintable`
/// uses: no control characters and no separator other than the plain space.
///
/// The remaining unprintable categories (format, surrogate, private use and unassigned
/// characters) are not distinguishable in the standard library; a name holding one would be
/// accepted here where the reference rejects it, which can only ever add a candidate header,
/// never change an accepted club.
fn is_printable(text: &str) -> bool {
    text.chars().all(|character| {
        !character.is_control() && (!character.is_whitespace() || character == ' ')
    })
}

/// Parse the record's team list from the date anchor, then from each float anchor.
///
/// A record the counted table bound gives the exact offset of its team counts, and then the
/// anchors are not searched at all: that is the difference between a record that starts at a
/// club header and one whose own bytes begin somewhere inside a larger row.
fn read_team_list(
    game_db: &[u8],
    record_start: i64,
    record_end: i64,
    layout: &TeamListLayout,
    counts_start: Option<i64>,
) -> TeamList {
    if let Some(counts_start) = counts_start {
        return parse_team_list(
            game_db,
            counts_start - layout.counts_offset,
            record_end,
            layout,
        )
        .unwrap_or(TeamList::EMPTY);
    }
    let search_start = usize::try_from(record_start).unwrap_or(usize::MAX);
    let search_end = usize::try_from(record_end).unwrap_or(usize::MAX);
    if let Some(triple_at) = find_bytes(game_db, layout.null_date_triple, search_start, search_end)
        && let Some(team_list) = parse_team_list(game_db, triple_at as i64, record_end, layout)
    {
        return team_list;
    }
    let float_search_start = record_start + layout.minimum_float_anchor_record_offset;
    let mut hit = find_bytes(
        game_db,
        layout.float_anchor,
        float_search_start.max(0) as usize,
        search_end,
    );
    while let Some(float_hit) = hit {
        if let Some(team_list) = parse_team_list(
            game_db,
            float_hit as i64 - layout.float_anchor_offset,
            record_end,
            layout,
        ) {
            return team_list;
        }
        hit = find_bytes(game_db, layout.float_anchor, float_hit + 1, search_end);
    }
    TeamList::EMPTY
}

/// Read the team ids of a list starting at `team_list_start`; None when it does not fit.
fn parse_team_list(
    game_db: &[u8],
    team_list_start: i64,
    record_end: i64,
    layout: &TeamListLayout,
) -> Option<TeamList> {
    let mut cursor = team_list_start + layout.counts_offset;
    for (entry_bytes, lead_byte) in [
        (layout.first_entry_bytes, layout.first_entry_lead_byte),
        (layout.second_entry_bytes, layout.second_entry_lead_byte),
    ] {
        if cursor >= record_end {
            return None;
        }
        let entries_start = cursor + 1;
        let entries_end = entries_start + byte_at(game_db, cursor)? as i64 * entry_bytes;
        if entries_end > record_end {
            return None;
        }
        let mut entry_start = entries_start;
        while entry_start < entries_end {
            if byte_at(game_db, entry_start)? as i64 != lead_byte {
                return None;
            }
            entry_start += entry_bytes;
        }
        cursor = entries_end;
    }
    let team_count_at = cursor + layout.filler_bytes;
    if team_count_at >= record_end {
        return None;
    }
    let team_count = byte_at(game_db, team_count_at)? as i64;
    if !(layout.team_count_range.0 <= team_count && team_count <= layout.team_count_range.1) {
        return None;
    }
    let team_ids_start = team_count_at + 1;
    if team_ids_start + team_count * 4 > record_end {
        return None;
    }
    let team_ids = read_team_ids(game_db, team_ids_start, team_count, layout)?;
    let affiliate_count_offset = team_ids_start + team_count * 4;
    let gender_at = team_count_at + layout.gender_offset_from_team_count;
    let gender = if team_list_start <= gender_at && gender_at < record_end {
        byte_at(game_db, gender_at).map(u32::from)
    } else {
        None
    };
    Some(TeamList {
        team_ids,
        affiliate_team_ids: parse_affiliate_team_ids(
            game_db,
            affiliate_count_offset,
            record_end,
            layout,
        ),
        affiliate_count_offset: Some(affiliate_count_offset),
        gender,
    })
}

/// `count` team ids starting at `start`, all of which must be inside `team_id_range`.
fn read_team_ids(
    game_db: &[u8],
    start: i64,
    count: i64,
    layout: &TeamListLayout,
) -> Option<Vec<u32>> {
    let mut team_ids = Vec::with_capacity(count as usize);
    for index in 0..count {
        let team_id = u32_at(game_db, start + index * 4)?;
        if !(layout.team_id_range.0 <= team_id as i64 && (team_id as i64) <= layout.team_id_range.1)
        {
            return None;
        }
        team_ids.push(team_id);
    }
    Some(team_ids)
}

/// The ids of the affiliated-team list that follows a club's own team ids.
///
/// Empty when the count is outside `affiliate_count_range`, the list does not fit inside the
/// record, or an id lies outside `team_id_range`.
fn parse_affiliate_team_ids(
    game_db: &[u8],
    count_offset: i64,
    record_end: i64,
    layout: &TeamListLayout,
) -> Vec<u32> {
    if count_offset >= record_end {
        return Vec::new();
    }
    let Some(affiliate_count) = byte_at(game_db, count_offset) else {
        return Vec::new();
    };
    let count = affiliate_count as i64;
    if !(layout.affiliate_count_range.0 <= count && count <= layout.affiliate_count_range.1)
        || count == 0
    {
        return Vec::new();
    }
    let ids_start = count_offset + 1;
    if ids_start + count * 4 > record_end {
        return Vec::new();
    }
    read_team_ids(game_db, ids_start, count, layout).unwrap_or_default()
}

/// A club's own teams, in stored slot order.
fn teams_in_slot_order(club_uid: u32, team_ids: &[u32]) -> Vec<Team> {
    team_ids
        .iter()
        .enumerate()
        .map(|(slot, &team_id)| Team {
            team_id,
            slot: slot as u32,
            club_uid,
            is_affiliate: false,
        })
        .collect()
}

/// Map each team id to (club uid, slot); club uids must already be unique.
fn map_teams_to_clubs(
    records: &[ClubRecord],
    teams_by_record: &[Vec<Team>],
) -> Result<HashMap<u32, (u32, u32)>> {
    let mut team_to_club: HashMap<u32, (u32, u32)> = HashMap::new();
    for (record, teams) in records.iter().zip(teams_by_record.iter()) {
        for team in teams {
            if let Some(claiming) = team_to_club.get(&team.team_id) {
                let repeat = if claiming.0 == record.uid {
                    "twice by one club"
                } else {
                    "by two clubs"
                };
                return Err(layout_mismatch(format!(
                    "team id {} is listed {repeat}",
                    team.team_id
                )));
            }
            team_to_club.insert(team.team_id, (record.uid, team.slot));
        }
    }
    Ok(team_to_club)
}

/// What the affiliated-team lists link together.
struct AffiliateLinks {
    /// The affiliate teams of each club record, in record order, ready to follow that
    /// club's own teams.
    teams_by_record: Vec<Vec<Team>>,
    team_to_club: HashMap<u32, (u32, u32)>,
    parent_by_club_uid: HashMap<u32, u32>,
}

/// Link each club record's affiliated-team list to the clubs that store those teams.
///
/// An id counts as linked only when it names a team of another club that no earlier list has
/// claimed, so a stray count byte after a team list cannot invent an affiliate. An id that
/// does not is left out; the ids that do link keep their order and follow the controlling
/// club's own slots.
fn link_affiliate_teams(
    records: &[ClubRecord],
    team_lists: &[TeamList],
    teams_by_record: &[Vec<Team>],
    team_to_club: &HashMap<u32, (u32, u32)>,
) -> AffiliateLinks {
    let mut teams_by_affiliate_record: Vec<Vec<Team>> = Vec::with_capacity(records.len());
    let mut affiliate_team_to_club: HashMap<u32, (u32, u32)> = HashMap::new();
    let mut parent_by_club_uid: HashMap<u32, u32> = HashMap::new();
    for ((record, team_list), own_teams) in records
        .iter()
        .zip(team_lists.iter())
        .zip(teams_by_record.iter())
    {
        let mut affiliate_teams: Vec<Team> = Vec::new();
        for &team_id in &team_list.affiliate_team_ids {
            let Some(&storing_club) = team_to_club.get(&team_id) else {
                continue;
            };
            if storing_club.0 == record.uid
                || affiliate_team_to_club.contains_key(&team_id)
                || affiliate_teams.iter().any(|team| team.team_id == team_id)
            {
                continue;
            }
            affiliate_teams.push(Team {
                team_id,
                slot: (own_teams.len() + affiliate_teams.len()) as u32,
                club_uid: storing_club.0,
                is_affiliate: true,
            });
        }
        for team in &affiliate_teams {
            affiliate_team_to_club.insert(team.team_id, (record.uid, team.slot));
            parent_by_club_uid
                .entry(team.club_uid)
                .or_insert(record.uid);
        }
        teams_by_affiliate_record.push(affiliate_teams);
    }
    AffiliateLinks {
        teams_by_record: teams_by_affiliate_record,
        team_to_club: affiliate_team_to_club,
        parent_by_club_uid,
    }
}

/// Walk the status table once, in club index order, reading each club's reputation and last
/// league position.
///
/// Until a hit is accepted each search runs to the end of the buffer, and the walk gives up
/// after `maximum_leading_misses` clubs in a row miss. After that, a hit must start at most
/// `search_window_bytes` past the cursor. Club index 0 has no status record at all.
fn read_statuses(
    game_db: &[u8],
    records_in_index_order: &[&ClubRecord],
    layout: &ClubStatusLayout,
) -> Vec<(Option<u32>, Option<u32>)> {
    let buffer_length = game_db.len() as i64;
    let mut statuses: Vec<(Option<u32>, Option<u32>)> =
        Vec::with_capacity(records_in_index_order.len());
    let mut cursor = 0i64;
    let mut previous_ordinal = -1i64;
    let mut found_first_status = false;
    let mut leading_misses = 0i64;
    for record in records_in_index_order {
        if record.club_index == 0 {
            statuses.push((None, None));
            continue;
        }
        let stored_uid = record.uid.wrapping_sub(1);
        let mut pair = [0u8; 8];
        pair[..4].copy_from_slice(&stored_uid.to_le_bytes());
        pair[4..].copy_from_slice(&stored_uid.to_le_bytes());
        let search_end = if found_first_status {
            cursor + layout.search_window_bytes + 8
        } else {
            buffer_length
        };
        let mut status = (None, None);
        let mut accepted = false;
        let mut hit = find_bytes(game_db, &pair, cursor.max(0) as usize, search_end as usize);
        while let Some(status_hit) = hit {
            let status_hit = status_hit as i64;
            let ordinal_at = status_hit + layout.ordinal_offset;
            let kind_at = status_hit + layout.kind_offset;
            if ordinal_at >= 0
                && ordinal_at + 4 <= buffer_length
                && kind_at < buffer_length
                && let (Some(ordinal), Some(kind)) =
                    (u32_at(game_db, ordinal_at), byte_at(game_db, kind_at))
            {
                let ordinal = ordinal as i64;
                let kind = kind as i64;
                if previous_ordinal < ordinal
                    && ordinal < layout.ordinal_limit
                    && (kind == layout.normal_kind || kind == layout.stub_kind)
                {
                    accepted = true;
                    previous_ordinal = ordinal;
                    cursor = kind_at;
                    if kind == layout.normal_kind {
                        status = normal_status(game_db, status_hit, layout);
                    }
                    break;
                }
            }
            hit = find_bytes(
                game_db,
                &pair,
                (status_hit + 1).max(0) as usize,
                search_end as usize,
            );
        }
        statuses.push(status);
        if accepted {
            found_first_status = true;
        } else if !found_first_status {
            leading_misses += 1;
            if leading_misses >= layout.maximum_leading_misses {
                break;
            }
        }
    }
    statuses.resize(records_in_index_order.len(), (None, None));
    statuses
}

/// (reputation, last league position) from a normal status record.
fn normal_status(
    game_db: &[u8],
    status_hit: i64,
    layout: &ClubStatusLayout,
) -> (Option<u32>, Option<u32>) {
    let buffer_length = game_db.len() as i64;
    let position_at = status_hit + layout.position_offset;
    let last_league_position = byte_at(game_db, position_at).map(u32::from);
    let reputation_at = status_hit + layout.reputation_offset;
    let mut reputation = None;
    if reputation_at + 2 <= buffer_length
        && let Some(stored) = u16_at(game_db, reputation_at)
        && layout.reputation_range.0 <= stored as i64
        && (stored as i64) <= layout.reputation_range.1
    {
        reputation = Some(stored as u32);
    }
    (reputation, last_league_position)
}

/// Append `,"name":value` for an optional unsigned value.
fn push_option_number(out: &mut String, name: &str, value: Option<u32>) {
    out.push_str(",\"");
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(value) => out.push_str(&value.to_string()),
        None => out.push_str("null"),
    }
}

#[cfg(test)]
mod tests {
    mod bug_history;

    use super::*;

    /// A layout with one count-prefixed step of two 4-byte entries.
    const TWO_STEPS: [RecordStep; 2] = [
        RecordStep {
            count_bytes: 0,
            lead_bytes: 8,
            strings: 0,
            tail_bytes: 0,
        },
        RecordStep {
            count_bytes: 1,
            lead_bytes: 4,
            strings: 0,
            tail_bytes: 0,
        },
    ];

    #[test]
    fn steps_walk_counts_and_leads() {
        // One 8-byte entry, then a count byte of 3 and three 4-byte entries.
        let mut data = vec![0u8; 8];
        data.push(3);
        data.extend_from_slice(&[0u8; 12]);
        assert_eq!(steps(&data, 0, &TWO_STEPS, 100), Some(21));
        // A count above the layout's maximum fails its step.
        assert_eq!(steps(&data, 0, &TWO_STEPS, 2), None);
        // Entries that do not fit the buffer fail their step.
        assert_eq!(steps(&data[..15], 0, &TWO_STEPS, 100), None);
        assert_eq!(steps(&data, 21, &TWO_STEPS[..1], 100), None);
    }

    #[test]
    fn steps_reject_a_truncated_count() {
        let data = [0u8; 7];
        assert_eq!(steps(&data, 0, &TWO_STEPS, 100), None);
        let data = [0u8; 8];
        assert_eq!(steps(&data, 0, &TWO_STEPS, 100), None);
    }

    fn framing_rows(first_footer: i64, first_uid: u32) -> Vec<TableRecord> {
        [(5, first_footer, first_uid), (first_footer + 12, 180, 400)]
            .map(|(body_start, footer_start, unique_id)| TableRecord {
                body_start,
                footer_start,
                unique_id,
                team_counts_start: body_start + 1,
            })
            .into()
    }

    fn scanned_second_club() -> ClubRecord {
        ClubRecord {
            record_start: 80,
            club_index: 1,
            uid: 201,
            nation_id: None,
            fa_nation_id: 0,
            city_id: None,
            name: String::new(),
            short_name: String::new(),
            closing_header_at: None,
            team_counts_start: None,
        }
    }

    #[test]
    fn overlapping_club_walks_require_exact_boundaries_and_identity() {
        let options = [
            framing_rows(71, 200), // range contains the anchor, but the boundary is wrong
            framing_rows(80, 200),
            framing_rows(80, 300), // right boundary, wrong identity
        ];
        let rows = choose_club_table(3, options.into_iter(), &[scanned_second_club()], 12)
            .expect("one walk agrees with the indexed anchor");
        assert_eq!((rows[0].footer_start, rows[0].unique_id), (80, 200));
    }

    #[test]
    fn unresolved_club_walks_report_evidence_instead_of_guessing() {
        // Both contain the same observed rows but a different, unobserved final footer.
        let mut other = framing_rows(80, 200);
        other[1].footer_start += 10;
        let tied = [other, framing_rows(80, 200)];
        let err = choose_club_table(3, tied.into_iter(), &[scanned_second_club()], 12)
            .err()
            .expect("two corroborated walks are still ambiguous");
        assert!(
            err.to_string()
                .contains("headers=3, walked=2, enclosing=2, matching=2, scanned=1")
        );

        let err = choose_club_table(
            2,
            [framing_rows(80, 200), framing_rows(71, 200)].into_iter(),
            &[],
            12,
        )
        .err()
        .expect("without anchors no tie can be broken");
        assert!(
            err.to_string()
                .contains("enclosing=2, matching=0, scanned=0")
        );
    }

    #[test]
    fn club_framing_distinguishes_failed_walks_from_out_of_range_anchors() {
        let scanned = [scanned_second_club()];
        let err = choose_club_table(1, std::iter::empty(), &scanned, 12)
            .err()
            .expect("a candidate header is not a completed walk");
        assert!(err.to_string().contains("headers=1, walked=0, enclosing=0"));

        let mut outside = framing_rows(45, 50);
        outside[1].footer_start = 75; // the observed body is at 92
        let err = choose_club_table(1, [outside].into_iter(), &scanned, 12)
            .err()
            .expect("an unrelated walk cannot replace the club table");
        assert!(err.to_string().contains("headers=1, walked=1, enclosing=0"));
    }

    fn counted_table_fixture(with_full_finance: bool) -> (Vec<u8>, usize) {
        let layouts = club_layouts(27).unwrap();
        let table = layouts.table;
        let mut bytes = vec![0xfe; 16]; // bytes from the preceding section
        let header = bytes.len();
        bytes.extend(2u32.to_le_bytes());
        bytes.push(0);
        for (ordinal, name) in ["First", "Second"].into_iter().enumerate() {
            let body = bytes.len();
            bytes.resize(body + 1 + table.prefix_bytes as usize, 0);
            bytes[body + 5..body + 9].copy_from_slice(layouts.records.anchor);
            for _ in 0..2 {
                bytes.extend((name.len() as u32).to_le_bytes());
                bytes.extend(name.as_bytes());
            }
            let full = with_full_finance && ordinal == 1;
            let tag = if full {
                table.full_finance_tag
            } else {
                table.empty_finance_tag
            };
            let finance = if full {
                fm27::CLUB_TABLE_27_1_1.full_finance
            } else {
                &[]
            };
            for (steps, tag) in [
                (table.after_names, Some(tag as u8)),
                (finance, None),
                (table.after_finance, None),
            ] {
                for step in steps {
                    let width = if step.count_bytes == 0 {
                        step.lead_bytes + step.tail_bytes
                    } else {
                        step.count_bytes // zero counted entries
                    };
                    bytes.resize(bytes.len() + width as usize, 0);
                }
                bytes.extend(tag);
            }
            bytes.extend((ordinal as u32).to_le_bytes());
            for _ in 0..2 {
                bytes.extend((200 + ordinal as u32).to_le_bytes());
            }
        }
        (bytes, header)
    }

    #[test]
    fn the_2721_club_walk_preserves_full_finance_and_still_requires_the_footer() {
        let (mut bytes, header) = counted_table_fixture(true);
        let info = crate::info::fixture_2721();
        let measured = club_layouts_for(&info).unwrap();
        let old = club_layouts(27).unwrap();
        assert!(walk_club_table(&bytes, header as i64, old.table).is_none());
        let (scanned, _) = scan_club_records(&bytes, measured.records);
        assert_eq!(
            bind_club_table(&bytes, scanned, &measured).unwrap().len(),
            2
        );
        bytes.pop();
        assert!(walk_club_table(&bytes, header as i64, measured.table).is_none());
    }

    #[test]
    fn the_2720_club_walk_uses_the_measured_finance_width_only_for_the_exact_build() {
        let (bytes, header) = counted_table_fixture(true);
        let mut info = crate::info::fixture_2721();
        info.build = "27.2.0+2531741".into();
        info.build_number = 2531741;
        let measured = club_layouts_for(&info).unwrap();
        assert_eq!(
            walk_club_table(&bytes, header as i64, measured.table)
                .unwrap()
                .len(),
            2
        );
        info.section_schemas[0].1 += 1;
        let borrowed = club_layouts_for(&info).unwrap();
        assert!(walk_club_table(&bytes, header as i64, borrowed.table).is_none());
    }

    #[test]
    fn counted_table_binds_scanned_club_and_rejects_truncated_count() {
        let (mut bytes, header) = counted_table_fixture(false);
        let layouts = club_layouts(27).unwrap();
        let (scanned, _) = scan_club_records(&bytes, layouts.records);
        assert_eq!(scanned.len(), 1);
        assert_eq!((scanned[0].club_index, scanned[0].uid), (1, 201));
        let bound = bind_club_table(&bytes, scanned, &layouts).expect("complete counted table");
        assert_eq!(
            bound.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["First", "Second"]
        );

        bytes[header..header + 4].copy_from_slice(&3u32.to_le_bytes());
        let (scanned, _) = scan_club_records(&bytes, layouts.records);
        let err = bind_club_table(&bytes, scanned, &layouts)
            .err()
            .expect("a missing third row is not a table");
        assert!(
            err.to_string()
                .contains("walked=0, enclosing=0, matching=0, scanned=1")
        );
    }

    #[test]
    fn gender_labels_match_the_reference_member_names() {
        assert_eq!(gender_label(0), "men");
        assert_eq!(gender_label(1), "women");
        assert_eq!(gender_label(2), "unknown");
        assert_eq!(gender_label(255), "unknown");
    }

    #[test]
    fn printable_names_reject_control_characters_and_odd_separators() {
        assert!(is_printable("KF Tirana"));
        assert!(is_printable("Besëlidhja Lezhë 2"));
        assert!(!is_printable("Tirana\n"));
        assert!(!is_printable("Tir\u{7f}ana"));
        assert!(!is_printable("Tir\u{a0}ana"));
    }

    #[test]
    fn a_club_json_line_matches_the_reference_shape() {
        let club = Club {
            uid: 61,
            name: "KF Tirana".into(),
            short_name: "Tirana".into(),
            nation_id: Some(126),
            fa_nation_id: 126,
            city_id: Some(7598),
            teams: vec![
                Team {
                    team_id: 53,
                    slot: 0,
                    club_uid: 61,
                    is_affiliate: false,
                },
                Team {
                    team_id: 31506,
                    slot: 1,
                    club_uid: 61,
                    is_affiliate: false,
                },
            ],
            parent_club_uid: None,
            parent_club_name: None,
            reputation: Some(4254),
            last_league_position: Some(6),
            unique_id: Some(61),
            gender: Some(0),
        };
        assert_eq!(
            club.json_line(),
            "{\"uid\":61,\"name\":\"KF Tirana\",\"short_name\":\"Tirana\",\"nation_id\":126,\
             \"fa_nation_id\":126,\"city_id\":7598,\"teams\":[{\"team_id\":53,\"slot\":0,\
             \"club_uid\":61,\"is_affiliate\":false},{\"team_id\":31506,\"slot\":1,\
             \"club_uid\":61,\"is_affiliate\":false}],\"parent_club_uid\":null,\
             \"parent_club_name\":null,\"reputation\":4254,\"last_league_position\":6,\
             \"unique_id\":61,\"gender\":\"men\",\"gender_code\":0}"
        );
    }

    /// The club layouts a save of this build reads with.
    fn layouts_for(game: &str, build: &str) -> ClubLayouts {
        let info = SaveInfo {
            game: game.to_owned(),
            build: build.to_owned(),
            build_number: build.split('+').nth(1).unwrap().parse().unwrap(),
            known_build: true,
            db_version: String::new(),
            game_date: None,
            time_slot: 0,
            section_schemas: Vec::new(),
        };
        club_layouts_for(&info).expect("the game's club layouts")
    }

    #[test]
    fn the_2711_club_table_is_the_2711_save_s_own() {
        // 27.1.1 moved five bytes into the finance block that closes a full-finance club row;
        // older and unmeasured builds still use 27.0.0's numbers.
        let newest = layouts_for("FM27", "27.1.1+2511875").table;
        let previous = layouts_for("FM27", "27.0.0+2486695").table;
        assert_eq!(
            newest.full_finance.last().map(|step| step.lead_bytes),
            Some(72)
        );
        assert_eq!(
            previous.full_finance.last().map(|step| step.lead_bytes),
            Some(67)
        );
        // The build is the only thing that selects it: an unregistered build borrows 27.0.0's.
        let borrowed = layouts_for("FM27", "27.2.0+9999999").table;
        assert_eq!(
            borrowed.full_finance.last().map(|step| step.lead_bytes),
            Some(67)
        );
    }
}
