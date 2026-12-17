//! Decoding one located player record into a `Player`.
//!
//! `scan.rs` locates the records and name pools; this module turns one located record into
//! a public `Player`. A `PlayerDecoder`, built once per save from the save's layouts, its
//! name pools and its in-game clock, holds everything a record decode needs, so decoding
//! never repeats a layout lookup or a pool walk. The person fields (names, birth date,
//! nations, personality, traits) come from the player's person block, which is searched for
//! inside the record's window by its personality marker and validated backwards from it;
//! without a validating block the person fields stay None or empty, never guessed.
//!
//! The club-side fields come from the club index: a player's registered team id is joined to
//! the club that fields that team, and a home-grown club reference is joined to its club the
//! same way. Fields that need the contract chain or the suspension list are not part of this
//! decoder itself. The table reader joins those fields to the decoded records.

use std::collections::HashMap;
use std::time::Instant;

use crate::clubs::ClubIndex;
use crate::container::{Container, Error, Result};
use crate::contracts::{Contract, chain::ContractDecoder};
use crate::info::{Date, SaveInfo, decode_date};
use crate::json::{self, push_json_string};
use crate::layouts::{PersonBlockLayout, PlayerRecordLayout, fm26, fm27};
use crate::persons::PersonDecoder;
pub use crate::persons::{Personality, TraitCode};
use crate::scan::{
    MISSING_REFERENCE, NamePools, PlayerRecords, closing_person_header, locate_name_pools,
    locate_player_records, player_layouts,
};
use crate::suspensions::{self, Suspension};
use crate::tables::session::{ColumnValue, ReadSession, RowBatch};

fn u16_at(buf: &[u8], at: usize) -> Option<u16> {
    let bytes = buf.get(at..at + 2)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn i16_at(buf: &[u8], at: usize) -> Option<i16> {
    let bytes = buf.get(at..at + 2)?;
    Some(i16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(buf: &[u8], at: usize) -> Option<u32> {
    let bytes = buf.get(at..at + 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Current and potential ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ability {
    pub current: u32,
    /// None when the save stores a range code instead.
    pub potential: Option<u32>,
    /// The stored negative code when potential is unknown, else None.
    pub potential_range_code: Option<i32>,
}

/// A player's reputation figures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reputation {
    pub bucket: u32,
    pub home: u32,
    pub current: u32,
    pub world: u32,
}

/// The 52 non-foot attributes, in the layout's `attribute_field_order`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attributes {
    pub values: [u8; 52],
}

/// The 15 position ratings, in the rating array order (gk first, wbr last).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Positions {
    pub values: [u8; 15],
}

/// A player record decoded from the save's game database.
///
/// Person fields stay None or empty when no person block validates.
#[derive(Debug, Clone)]
pub struct Player {
    pub uid: u32,
    pub unique_id: Option<u32>,
    pub name: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub common_name: Option<String>,
    pub full_name: Option<String>,
    pub legal_name: Option<String>,
    pub birth_date: Option<Date>,
    pub age: Option<u32>,
    pub nation_id: Option<u32>,
    pub second_nation_ids: Vec<u32>,
    pub home_grown_nation_ids: Vec<u32>,
    /// Uids of clubs the player is home grown for, in relation-list order; an entry is None
    /// when its club index resolves to no club, but still keeps its position.
    pub home_grown_club_uids: Vec<Option<u32>>,
    /// Denormalised names for `home_grown_club_uids`, None wherever those are.
    pub home_grown_club_names: Vec<Option<String>>,
    pub height_cm: u32,
    pub ability: Ability,
    pub reputation: Reputation,
    /// The club fielding the player's registered team; for a team an affiliate club stores,
    /// the club controlling it. None for a free agent or an unresolved team.
    pub club_uid: Option<u32>,
    pub club_name: Option<String>,
    pub club_short_name: Option<String>,
    pub club_nation_id: Option<u32>,
    pub club_fa_nation_id: Option<u32>,
    pub club_reputation: Option<u32>,
    pub club_last_league_position: Option<u32>,
    pub team_id: Option<u32>,
    /// The team's slot in `club_uid`'s team list: its own slots first, then the teams it
    /// controls at affiliate clubs.
    pub team_slot: Option<u32>,
    /// The club whose record stores the player's team, when another club controls it.
    pub team_club_uid: Option<u32>,
    pub team_club_name: Option<String>,
    pub club_join_date: Option<Date>,
    pub natural_positions: Vec<&'static str>,
    pub accomplished_positions: Vec<&'static str>,
    pub personality: Option<Personality>,
    pub attributes: Attributes,
    pub raw_attributes: Attributes,
    pub left_foot: u32,
    pub right_foot: u32,
    pub raw_left_foot: u32,
    pub raw_right_foot: u32,
    pub positions: Positions,
    pub transfer_value: Option<u32>,
    pub transfer_value_state: &'static str,
    pub raw_condition: u32,
    pub raw_match_sharpness: u32,
    pub traits: Vec<TraitCode>,
    pub trait_bits: Option<u64>,
    pub contract: Option<Box<Contract>>,
    pub suspensions: Vec<Suspension>,
}

/// The 1-to-20 display scale, which the patch layer shares so a written byte and a displayed
/// level cannot disagree.
fn scale_attribute(raw: u8) -> u8 {
    crate::patch::displayed_attribute(raw)
}

/// How a raw transfer value word becomes a value and its state.
fn transfer_value(raw: u32, placeholder: i64) -> (Option<u32>, &'static str) {
    if raw == MISSING_REFERENCE {
        return (None, "unset");
    }
    if raw as i64 == placeholder {
        return (None, "placeholder");
    }
    if raw == 0 {
        return (None, "zero");
    }
    (Some(raw), "ok")
}

/// (natural_positions, accomplished_positions): best rating first, ties in array order.
///
/// The qualifying scale is only 15 to 20, so walking the ratings by value band gives the
/// sorted order without allocating or sorting; ties keep rating-array order, the same
/// order the reference emits.
fn derived_positions(
    ratings: &[u8],
    position_codes: &'static [&'static str],
) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut natural = Vec::new();
    let mut accomplished = Vec::new();
    for band in (18u8..=20).rev() {
        for (index, rating) in ratings.iter().copied().enumerate() {
            if rating == band {
                natural.push(position_codes[index]);
            }
        }
    }
    for band in (15u8..=17).rev() {
        for (index, rating) in ratings.iter().copied().enumerate() {
            if rating == band {
                accomplished.push(position_codes[index]);
            }
        }
    }
    (natural, accomplished)
}

/// What one registered team id resolves to: the club that fields the team, and the club
/// whose record stores it when another club controls it.
struct TeamFields {
    club_uid: u32,
    club_name: String,
    club_short_name: String,
    club_nation_id: Option<u32>,
    club_fa_nation_id: u32,
    club_reputation: Option<u32>,
    club_last_league_position: Option<u32>,
    team_slot: u32,
    team_club_uid: Option<u32>,
    team_club_name: Option<String>,
}

/// The team-to-club join of one club index: every team id, resolved once per save.
///
/// A team another club controls is fielded by that club, in a slot of its team list, and the
/// club whose record stores the team is reported separately as the registration club.
fn team_fields(club_index: &ClubIndex) -> HashMap<u32, TeamFields> {
    let mut teams = HashMap::with_capacity(club_index.team_to_club.len());
    for (&team_id, &(storing_club_uid, stored_slot)) in &club_index.team_to_club {
        let (club_uid, team_slot, team_club_uid, team_club_name) =
            match club_index.affiliate_team_to_club.get(&team_id) {
                Some(&(fielding_club_uid, slot)) => (
                    fielding_club_uid,
                    slot,
                    Some(storing_club_uid),
                    club_index
                        .club(storing_club_uid)
                        .map(|club| club.name.clone()),
                ),
                None => (storing_club_uid, stored_slot, None, None),
            };
        let Some(club) = club_index.club(club_uid) else {
            continue;
        };
        teams.insert(
            team_id,
            TeamFields {
                club_uid,
                club_name: club.name.clone(),
                club_short_name: club.short_name.clone(),
                club_nation_id: club.nation_id,
                club_fa_nation_id: club.fa_nation_id,
                club_reputation: club.reputation,
                club_last_league_position: club.last_league_position,
                team_slot,
                team_club_uid,
                team_club_name,
            },
        );
    }
    teams
}

/// Decodes player records for one save; built once, then `decode` per located record.
pub struct PlayerDecoder<'a> {
    records: &'a PlayerRecordLayout,
    persons: PersonDecoder<'a>,
    person_window_start_offset: i64,
    teams: HashMap<u32, TeamFields>,
}

/// A player record's bounds and any independently validated person block.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlayerWindow {
    pub start: i64,
    pub end: i64,
    pub is_last: bool,
    pub pindex: u32,
    pub object_end: Option<i64>,
    pub person_start: Option<i64>,
}

impl<'a> PlayerDecoder<'a> {
    pub fn new(
        records: &'a PlayerRecordLayout,
        persons: &'a PersonBlockLayout,
        pools: &'a NamePools,
        clock: Date,
        clubs: &'a ClubIndex,
    ) -> Self {
        Self {
            records,
            persons: PersonDecoder::new(persons, pools, clock, clubs),
            person_window_start_offset: persons.window_start_offset,
            teams: team_fields(clubs),
        }
    }

    /// Decode one player record whose window ends at `window_end` (the next record's
    /// offset, or the section length for the last record).
    pub fn decode(
        &self,
        buf: &[u8],
        record_offset: u64,
        window_end: u64,
        is_last: bool,
    ) -> Result<Player> {
        self.decode_record(buf, record_offset, window_end, is_last)
            .map(|(player, _)| player)
    }

    pub(crate) fn decode_record(
        &self,
        buf: &[u8],
        record_offset: u64,
        window_end: u64,
        is_last: bool,
    ) -> Result<(Player, PlayerWindow)> {
        let layout = self.records;
        let base = record_offset as i64;
        let at = |offset: i64| (base + offset) as usize;
        let uid = u32_at(buf, at(layout.uid_offset))
            .ok_or_else(|| Error::Corrupt("game_db: a player record is truncated".into()))?;
        let pindex = u32_at(buf, at(layout.pindex_offset))
            .ok_or_else(|| Error::Corrupt("game_db: a player record is truncated".into()))?;
        let home_reputation = u16_at(buf, at(layout.home_reputation_offset)).unwrap_or(0) as u32;
        let current_reputation =
            u16_at(buf, at(layout.current_reputation_offset)).unwrap_or(0) as u32;
        let world_reputation = u16_at(buf, at(layout.world_reputation_offset)).unwrap_or(0) as u32;
        let current_ability = u16_at(buf, at(layout.current_ability_offset)).unwrap_or(0) as u32;
        let potential_raw = i16_at(buf, at(layout.potential_ability_offset)).unwrap_or(0);
        let reputation_bucket = buf[at(layout.reputation_bucket_offset)] as u32;
        let stored_team_id = u32_at(buf, at(layout.team_id_offset)).unwrap_or(MISSING_REFERENCE);

        let ability = if potential_raw < 0 {
            Ability {
                current: current_ability,
                potential: None,
                potential_range_code: Some(potential_raw as i32),
            }
        } else {
            Ability {
                current: current_ability,
                potential: Some(potential_raw as u32),
                potential_range_code: None,
            }
        };
        let reputation = Reputation {
            bucket: reputation_bucket,
            home: home_reputation,
            current: current_reputation,
            world: world_reputation,
        };
        let team_id = (stored_team_id != MISSING_REFERENCE).then_some(stored_team_id);
        let fields = team_id.and_then(|team_id| self.teams.get(&team_id));

        let ratings = &buf
            [at(layout.ratings_offset)..at(layout.ratings_offset) + layout.ratings_count as usize];
        let positions = Positions {
            values: ratings
                .try_into()
                .expect("the layout's rating count matches Positions"),
        };
        let (natural_positions, accomplished_positions) =
            derived_positions(ratings, layout.position_codes);

        let attributes_start = at(layout.attributes_offset);
        let raw_attribute_bytes =
            &buf[attributes_start..attributes_start + layout.attribute_count as usize];
        let left_foot_index = layout.left_foot_index as usize;
        let right_foot_index = layout.right_foot_index as usize;
        let raw_left_foot = raw_attribute_bytes[left_foot_index] as u32;
        let raw_right_foot = raw_attribute_bytes[right_foot_index] as u32;
        let left_foot = scale_attribute(raw_attribute_bytes[left_foot_index]) as u32;
        let right_foot = scale_attribute(raw_attribute_bytes[right_foot_index]) as u32;
        // The 54 stored bytes hold the 52 non-foot attributes: everything before the first
        // foot byte, then everything after the second, in `attribute_field_order`.
        let (first_foot, second_foot) = (
            left_foot_index.min(right_foot_index),
            left_foot_index.max(right_foot_index),
        );
        let mut raw_attributes = Attributes { values: [0; 52] };
        let mut attributes = Attributes { values: [0; 52] };
        for (index, raw) in raw_attribute_bytes.iter().copied().enumerate() {
            if index == first_foot || index == second_foot {
                continue;
            }
            let output_index = if index < first_foot {
                index
            } else if index < second_foot {
                index - 1
            } else {
                index - 2
            };
            raw_attributes.values[output_index] = raw;
            attributes.values[output_index] = scale_attribute(raw);
        }

        let transfer_value_raw =
            u32_at(buf, at(layout.transfer_value_offset)).unwrap_or(MISSING_REFERENCE);
        let (transfer_value, transfer_value_state) =
            transfer_value(transfer_value_raw, layout.transfer_value_placeholder);
        let club_join_date = decode_date(buf, at(layout.club_join_date_offset) as u64);
        let raw_match_sharpness =
            u16_at(buf, at(layout.match_sharpness_offset)).unwrap_or(0) as u32;
        let raw_condition = u16_at(buf, at(layout.condition_offset)).unwrap_or(0) as u32;
        let height_cm = buf[at(layout.height_offset)] as u32;

        // The next record's own header bounds the header that closes this player's object.
        let next_uid = if is_last {
            None
        } else {
            u32_at(buf, (window_end as i64 + layout.uid_offset) as usize)
        };
        let closing = closing_person_header(
            buf,
            pindex,
            at(layout.decode_extent),
            window_end as usize,
            uid,
            next_uid,
        );
        let unique_id = closing.map(|(_, uid)| uid);
        let person_window_end = closing.map_or(window_end as usize, |(offset, _)| offset);
        let person = self.persons.decode_person(
            buf,
            at(self.person_window_start_offset),
            person_window_end,
        )?;
        let person_start = person.as_ref().map(|person| person.start_offset);
        let (
            name,
            first_name,
            last_name,
            common_name,
            full_name,
            legal_name,
            birth_date,
            age,
            nation_id,
            second_nation_ids,
            home_grown_nation_ids,
            home_grown_club_uids,
            home_grown_club_names,
            personality,
            trait_bits,
            traits,
        ) = match person {
            Some(person) => (
                person.name,
                person.first_name,
                person.last_name,
                person.common_name,
                person.full_name,
                person.legal_name,
                person.birth_date,
                person.age,
                person.nation_id,
                person.second_nation_ids,
                person.home_grown_nation_ids,
                person.home_grown_club_uids,
                person.home_grown_club_names,
                Some(person.personality),
                Some(person.trait_bits),
                person.traits,
            ),
            None => (
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                None,
                None,
                Vec::new(),
            ),
        };

        let player = Player {
            uid,
            unique_id,
            name,
            first_name,
            last_name,
            common_name,
            full_name,
            legal_name,
            birth_date,
            age,
            nation_id,
            second_nation_ids,
            home_grown_nation_ids,
            home_grown_club_uids,
            home_grown_club_names,
            height_cm,
            ability,
            reputation,
            club_uid: fields.map(|fields| fields.club_uid),
            club_name: fields.map(|fields| fields.club_name.clone()),
            club_short_name: fields.map(|fields| fields.club_short_name.clone()),
            club_nation_id: fields.and_then(|fields| fields.club_nation_id),
            club_fa_nation_id: fields.map(|fields| fields.club_fa_nation_id),
            club_reputation: fields.and_then(|fields| fields.club_reputation),
            club_last_league_position: fields.and_then(|fields| fields.club_last_league_position),
            team_id,
            team_slot: fields.map(|fields| fields.team_slot),
            team_club_uid: fields.and_then(|fields| fields.team_club_uid),
            team_club_name: fields.and_then(|fields| fields.team_club_name.clone()),
            club_join_date,
            natural_positions,
            accomplished_positions,
            personality,
            attributes,
            raw_attributes,
            left_foot,
            right_foot,
            raw_left_foot,
            raw_right_foot,
            positions,
            transfer_value,
            transfer_value_state,
            raw_condition,
            raw_match_sharpness,
            traits,
            trait_bits,
            contract: None,
            suspensions: Vec::new(),
        };
        let window = PlayerWindow {
            start: base,
            end: window_end as i64,
            is_last,
            pindex,
            object_end: closing.map(|(offset, _)| offset as i64),
            person_start,
        };
        Ok((player, window))
    }
}

/// Every player of one save, with what each stage of the read cost.
pub struct PlayerTable {
    pub players: Vec<Player>,
    /// How many records only the completeness pass found.
    pub markerless: usize,
    /// The layout the rows were decoded with; they are meaningless without it.
    pub layout: &'static PlayerRecordLayout,
    pub section_ms: f64,
    pub locate_ms: f64,
    pub clubs_ms: f64,
    pub suspensions_ms: f64,
    pub decode_ms: f64,
}

/// Name pools, player record locations and the layout used to decode them.
pub(crate) struct PlayerIndex {
    pub records: PlayerRecords,
    pub clock: Date,
    pub pools: NamePools,
    pub record_layout: &'static PlayerRecordLayout,
    pub locate_ms: f64,
    major: u16,
    pub person_layout: &'static PersonBlockLayout,
}

impl PlayerIndex {
    pub fn load(bytes: &[u8], info: &SaveInfo) -> Result<Self> {
        let major = info
            .game
            .strip_prefix("FM")
            .and_then(|major| major.parse::<u16>().ok());
        let Some((record_layout, person_layout, pool_layout)) = major.and_then(player_layouts)
        else {
            return Err(Error::Corrupt(format!(
                "{} is a game this reader carries no player layouts for",
                info.game
            )));
        };
        let Some(clock) = info.game_date else {
            return Err(Error::Corrupt(
                "the save's in-game date is unreadable, so person blocks and ages cannot be decoded".into(),
            ));
        };
        let started = Instant::now();
        let pools = locate_name_pools(bytes, pool_layout)?;
        let records = locate_player_records(bytes, pools.end_offset, record_layout)?;
        Ok(Self {
            records,
            clock,
            pools,
            record_layout,
            person_layout,
            major: major.expect("a resolved layout has a major version"),
            locate_ms: started.elapsed().as_secs_f64() * 1000.0,
        })
    }

    pub(crate) fn major(&self) -> u16 {
        self.major
    }

    pub(crate) fn row_at(
        &self,
        bytes: &[u8],
        clubs: &ClubIndex,
        position: usize,
    ) -> Result<(Player, PlayerWindow)> {
        let offsets = &self.records.record_offsets;
        let offset = offsets[position];
        let next = offsets.get(position + 1).copied();
        let decoder = PlayerDecoder::new(
            self.record_layout,
            self.person_layout,
            &self.pools,
            self.clock,
            clubs,
        );
        decoder.decode_record(
            bytes,
            offset,
            next.unwrap_or(bytes.len() as u64),
            next.is_none(),
        )
    }

    pub(crate) fn rows<'a>(
        &'a self,
        bytes: &'a [u8],
        clubs: &'a ClubIndex,
    ) -> impl Iterator<Item = Result<(Player, PlayerWindow)>> + 'a {
        let decoder = PlayerDecoder::new(
            self.record_layout,
            self.person_layout,
            &self.pools,
            self.clock,
            clubs,
        );
        let offsets = &self.records.record_offsets;
        offsets.iter().enumerate().map(move |(position, &offset)| {
            let next = offsets.get(position + 1).copied();
            decoder.decode_record(
                bytes,
                offset,
                next.unwrap_or(bytes.len() as u64),
                next.is_none(),
            )
        })
    }
}

pub(crate) struct PlayerBatch {
    pub table: PlayerTable,
    windows: Vec<PlayerWindow>,
}

impl PlayerBatch {
    pub fn rows(&self) -> impl ExactSizeIterator<Item = (&Player, PlayerWindow)> {
        self.table.players.iter().zip(self.windows.iter().copied())
    }
}

/// One club's players, as the players table writes them: the squad a reader wants, without
/// writing the other seventy-odd thousand rows it takes to find it.
///
/// The decode is the same one the players table pays — the records have to be found and read
/// either way — but only the club's rows are turned into JSON, which is the larger half of that
/// table's cost.
pub fn read_club(container: &Container, info: &SaveInfo, club_uid: u32) -> Result<Vec<String>> {
    let session = ReadSession::with_rules(container, info, false);
    let batch = session.players()?;
    let table = &batch.table;
    Ok(table
        .players
        .iter()
        .filter(|player| player.club_uid == Some(club_uid))
        .map(|player| player.json_line(table.layout))
        .collect())
}

/// Locate and decode every player of one save with their contracts and suspensions.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<PlayerTable> {
    Ok(read_from(&ReadSession::with_rules(container, info, false))?.table)
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<PlayerBatch> {
    let bytes = session.game_db()?;
    let clubs = session.clubs()?;
    let index = session.player_index()?;
    let (contract_layout, suspension_layout) = if index.major == 26 {
        (&fm26::CONTRACTS, &fm26::SUSPENSIONS)
    } else {
        (&fm27::CONTRACTS, &fm27::SUSPENSIONS)
    };
    let started = Instant::now();
    let contract_decoder = ContractDecoder::new(contract_layout, &clubs.index);
    let mut bans = suspensions::locate(
        &bytes.bytes,
        &index.records.record_offsets,
        suspension_layout,
    );
    let suspensions_located = Instant::now();
    let mut players = Vec::with_capacity(index.records.record_offsets.len());
    let mut windows = Vec::with_capacity(index.records.record_offsets.len());
    for (position, row) in index.rows(&bytes.bytes, &clubs.index).enumerate() {
        let (mut player, window) = row?;
        player.contract = contract_decoder
            .player_contract(&bytes.bytes, window, &player, &clubs.index, index.clock)?
            .map(Box::new);
        player.suspensions = bans.remove(&position).unwrap_or_default();
        players.push(player);
        windows.push(window);
    }
    let table = PlayerTable {
        players,
        markerless: index.records.markerless_count,
        layout: index.record_layout,
        section_ms: bytes.elapsed_ms,
        locate_ms: index.locate_ms,
        clubs_ms: clubs.total_ms,
        suspensions_ms: (suspensions_located - started).as_secs_f64() * 1000.0,
        decode_ms: suspensions_located.elapsed().as_secs_f64() * 1000.0,
    };
    Ok(PlayerBatch { table, windows })
}

impl PlayerTable {
    /// Every row's JSON line, in record offset order.
    pub fn json_lines(&self) -> Vec<String> {
        self.players
            .iter()
            .map(|player| player.json_line(self.layout))
            .collect()
    }

    pub(crate) fn contract_json_lines(&self) -> Vec<String> {
        self.players
            .iter()
            .filter_map(|player| player.contract.as_deref())
            .map(Contract::json_line)
            .collect()
    }

    pub(crate) fn suspension_json_lines(&self) -> Vec<String> {
        self.players
            .iter()
            .flat_map(|player| player.suspensions.iter().map(|ban| ban.row_json(player)))
            .collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        format!(
            "{} players ({} markerless) in {:.1} ms: locate {:.1} ms, club index {:.1} ms, \
             suspensions {:.1} ms, decode {:.1} ms (game_db section {:.1} ms)",
            self.players.len(),
            self.markerless,
            self.locate_ms + self.clubs_ms + self.suspensions_ms + self.decode_ms,
            self.locate_ms,
            self.clubs_ms,
            self.suspensions_ms,
            self.decode_ms,
            self.section_ms,
        )
    }
}

/// Keep only one chunk's archive JSON and projected columns live while the consumer writes it.
/// Existing unbounded readers still receive a single batch, including for an empty table.
pub(super) fn write_projected_batches<E>(
    players: &[Player],
    layout: &PlayerRecordLayout,
    batch_size: usize,
    mut write: impl FnMut(RowBatch<'_>) -> std::result::Result<(), E>,
) -> std::result::Result<(), E> {
    let capacity = players.len().min(batch_size);
    let mut json = Vec::with_capacity(capacity);
    let mut columns = Vec::with_capacity(capacity * PLAYER_COLUMNS);
    let mut chunks = players.chunks(batch_size);
    loop {
        for player in chunks.next().unwrap_or_default() {
            json.push(player.json_line(layout));
            columns.extend(player.columns());
        }
        write(RowBatch {
            json: &json,
            width: PLAYER_COLUMNS,
            columns: &columns,
        })?;
        if chunks.len() == 0 {
            return Ok(());
        }
        json.clear();
        columns.clear();
    }
}

/// The `players` columns the catalog projects: uid, name, club_uid, nation_id, age,
/// ability.current, ability.potential, transfer_value.
/// How many catalog columns a player row projects. The order must match
/// `fm_store::schema`'s players table (uid, unique_id, name, club, nation, age, CA, PA, value).
#[doc(hidden)]
pub const PLAYER_COLUMNS: usize = 9;

impl Player {
    /// The catalog's projected columns for this row, in schema order, taken from the same
    /// decoded values `json_line` writes.
    pub(crate) fn columns(&self) -> [ColumnValue<'_>; PLAYER_COLUMNS] {
        [
            ColumnValue::Integer(i64::from(self.uid)),
            ColumnValue::integer(self.unique_id),
            match &self.name {
                Some(name) => ColumnValue::Text(name),
                None => ColumnValue::Null,
            },
            ColumnValue::integer(self.club_uid),
            ColumnValue::integer(self.nation_id),
            ColumnValue::integer(self.age),
            ColumnValue::Integer(i64::from(self.ability.current)),
            ColumnValue::integer(self.ability.potential),
            ColumnValue::integer(self.transfer_value),
        ]
    }

    /// One JSON object per line, the same nested shape the reference
    /// `record_to_dict(record, json_ready=True)` produces.
    pub fn json_line(&self, layout: &PlayerRecordLayout) -> String {
        let mut out = String::with_capacity(1024);
        out.push('{');
        push_u32_field(&mut out, "uid", self.uid);
        push_option_u32_field(&mut out, "unique_id", self.unique_id);
        push_option_string_field(&mut out, "name", &self.name);
        push_option_string_field(&mut out, "first_name", &self.first_name);
        push_option_string_field(&mut out, "last_name", &self.last_name);
        push_option_string_field(&mut out, "common_name", &self.common_name);
        push_option_string_field(&mut out, "full_name", &self.full_name);
        push_option_string_field(&mut out, "legal_name", &self.legal_name);
        push_option_date_field(&mut out, "birth_date", self.birth_date);
        push_option_u32_field(&mut out, "age", self.age);
        push_option_u32_field(&mut out, "nation_id", self.nation_id);
        push_u32_list_field(&mut out, "second_nation_ids", &self.second_nation_ids);
        push_u32_list_field(
            &mut out,
            "home_grown_nation_ids",
            &self.home_grown_nation_ids,
        );
        push_option_u32_list_field(&mut out, "home_grown_club_uids", &self.home_grown_club_uids);
        push_option_string_list_field(
            &mut out,
            "home_grown_club_names",
            &self.home_grown_club_names,
        );
        push_u32_field(&mut out, "height_cm", self.height_cm);
        out.push_str("\"ability\":{");
        push_u32_field(&mut out, "current", self.ability.current);
        push_option_u32_field(&mut out, "potential", self.ability.potential);
        push_option_i32_field(
            &mut out,
            "potential_range_code",
            self.ability.potential_range_code,
        );
        trim_trailing_comma(&mut out);
        out.push_str("},");
        out.push_str("\"reputation\":{");
        push_u32_field(&mut out, "bucket", self.reputation.bucket);
        push_u32_field(&mut out, "home", self.reputation.home);
        push_u32_field(&mut out, "current", self.reputation.current);
        push_u32_field(&mut out, "world", self.reputation.world);
        trim_trailing_comma(&mut out);
        out.push_str("},");
        push_option_u32_field(&mut out, "club_uid", self.club_uid);
        push_option_string_field(&mut out, "club_name", &self.club_name);
        push_option_string_field(&mut out, "club_short_name", &self.club_short_name);
        push_option_u32_field(&mut out, "club_nation_id", self.club_nation_id);
        push_option_u32_field(&mut out, "club_fa_nation_id", self.club_fa_nation_id);
        push_option_u32_field(&mut out, "club_reputation", self.club_reputation);
        push_option_u32_field(
            &mut out,
            "club_last_league_position",
            self.club_last_league_position,
        );
        push_option_u32_field(&mut out, "team_id", self.team_id);
        push_option_u32_field(&mut out, "team_slot", self.team_slot);
        push_option_u32_field(&mut out, "team_club_uid", self.team_club_uid);
        push_option_string_field(&mut out, "team_club_name", &self.team_club_name);
        push_option_date_field(&mut out, "club_join_date", self.club_join_date);
        push_string_list_field(&mut out, "natural_positions", &self.natural_positions);
        push_string_list_field(
            &mut out,
            "accomplished_positions",
            &self.accomplished_positions,
        );
        out.push_str("\"personality\":{");
        const PERSONALITY_NAMES: [&str; 8] = [
            "adaptability",
            "ambition",
            "loyalty",
            "pressure",
            "professionalism",
            "sportsmanship",
            "temperament",
            "controversy",
        ];
        match self.personality {
            Some(personality) => {
                for (index, name) in PERSONALITY_NAMES.into_iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push('"');
                    out.push_str(name);
                    out.push_str("\":");
                    out.push_str(&(personality.values[index] as u32).to_string());
                }
            }
            // A missing group keeps every key, all None, the way the reference exports it.
            None => {
                for (index, name) in PERSONALITY_NAMES.into_iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push('"');
                    out.push_str(name);
                    out.push_str("\":null");
                }
            }
        }
        out.push_str("},");
        push_attributes_field(&mut out, "attributes", self.attributes.values, layout);
        push_attributes_field(
            &mut out,
            "raw_attributes",
            self.raw_attributes.values,
            layout,
        );
        push_u32_field(&mut out, "left_foot", self.left_foot);
        push_u32_field(&mut out, "right_foot", self.right_foot);
        push_u32_field(&mut out, "raw_left_foot", self.raw_left_foot);
        push_u32_field(&mut out, "raw_right_foot", self.raw_right_foot);
        out.push_str("\"positions\":{");
        const POSITION_NAMES: [&str; 15] = [
            "gk", "sw", "dl", "dc", "dr", "dm", "ml", "mc", "mr", "aml", "amc", "amr", "stc",
            "wbl", "wbr",
        ];
        for (index, name) in POSITION_NAMES.into_iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(name);
            out.push_str("\":");
            out.push_str(&(self.positions.values[index] as u32).to_string());
        }
        out.push_str("},");
        push_option_u32_field(&mut out, "transfer_value", self.transfer_value);
        push_string_field(&mut out, "transfer_value_state", self.transfer_value_state);
        push_u32_field(&mut out, "raw_condition", self.raw_condition);
        push_u32_field(&mut out, "raw_match_sharpness", self.raw_match_sharpness);
        out.push_str("\"traits\":[");
        for (index, trait_code) in self.traits.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            push_json_string(&mut out, trait_code.label);
        }
        out.push_str("],\"traits_code\":[");
        for (index, trait_code) in self.traits.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(&trait_code.code.to_string());
        }
        out.push_str("],");
        push_option_u64_field(&mut out, "trait_bits", self.trait_bits);
        self.write_registration_fields(&mut out);
        trim_trailing_comma(&mut out);
        out.push('}');
        out
    }

    fn write_registration_fields(&self, out: &mut String) {
        let loan = self.contract.as_deref().map(|contract| &contract.loan);
        out.push_str("\"on_loan\":");
        out.push_str(match loan.and_then(|loan| loan.on_loan) {
            Some(true) => "true,",
            Some(false) => "false,",
            None => "null,",
        });
        push_option_u32_field(
            out,
            "loan_parent_club_uid",
            loan.and_then(|loan| loan.parent_club_uid),
        );
        push_option_string_field(
            out,
            "loan_parent_club_name",
            loan.map_or(&None, |loan| &loan.parent_club_name),
        );
        push_option_date_field(out, "loan_start", loan.and_then(|loan| loan.start));
        push_option_date_field(out, "loan_end", loan.and_then(|loan| loan.end));
        out.push_str("\"contract\":");
        Contract::write_optional_json(out, self.contract.as_deref());
        out.push_str(",\"suspensions\":");
        json::array(out, &self.suspensions, Suspension::write_json);
    }
}

/// Remove the separator a field push leaves behind, before closing a group or the object.
fn trim_trailing_comma(out: &mut String) {
    if out.ends_with(',') {
        out.pop();
    }
}

fn push_u32_field(out: &mut String, name: &str, value: u32) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    out.push_str(&value.to_string());
    out.push(',');
}

fn push_option_u32_field(out: &mut String, name: &str, value: Option<u32>) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(value) => out.push_str(&value.to_string()),
        None => out.push_str("null"),
    }
    out.push(',');
}

fn push_option_i32_field(out: &mut String, name: &str, value: Option<i32>) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(value) => out.push_str(&value.to_string()),
        None => out.push_str("null"),
    }
    out.push(',');
}

fn push_option_u64_field(out: &mut String, name: &str, value: Option<u64>) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(value) => out.push_str(&value.to_string()),
        None => out.push_str("null"),
    }
    out.push(',');
}

fn push_option_string_field(out: &mut String, name: &str, value: &Option<String>) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(value) => push_json_string(out, value),
        None => out.push_str("null"),
    }
    out.push(',');
}

fn push_string_field(out: &mut String, name: &str, value: &str) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    push_json_string(out, value);
    out.push(',');
}

fn push_option_date_field(out: &mut String, name: &str, value: Option<Date>) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(date) => push_json_string(out, &date.to_string()),
        None => out.push_str("null"),
    }
    out.push(',');
}

fn push_u32_list_field(out: &mut String, name: &str, values: &[u32]) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&value.to_string());
    }
    out.push_str("],");
}

fn push_option_u32_list_field(out: &mut String, name: &str, values: &[Option<u32>]) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        match value {
            Some(value) => out.push_str(&value.to_string()),
            None => out.push_str("null"),
        }
    }
    out.push_str("],");
}

fn push_option_string_list_field(out: &mut String, name: &str, values: &[Option<String>]) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        match value {
            Some(value) => push_json_string(out, value),
            None => out.push_str("null"),
        }
    }
    out.push_str("],");
}

fn push_string_list_field(out: &mut String, name: &str, values: &[&'static str]) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        push_json_string(out, value);
    }
    out.push_str("],");
}

fn push_attributes_field(
    out: &mut String,
    name: &str,
    values: [u8; 52],
    layout: &PlayerRecordLayout,
) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":{");
    for (index, field_name) in layout.attribute_field_order.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(field_name);
        out.push_str("\":");
        out.push_str(&(values[index] as u32).to_string());
    }
    out.push_str("},");
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod club_tests {
    use super::*;

    fn real_save() -> Option<std::path::PathBuf> {
        let scout = std::env::var_os("FM27_SCOUT")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| std::path::PathBuf::from(home).join("Games/FM27-test/scout"))
            })?;
        let path = scout.join("state/current.fm");
        path.is_file().then_some(path)
    }

    #[test]
    fn a_club_squad_is_that_clubs_players_and_no_one_elses() {
        let Some(path) = real_save() else {
            return;
        };
        let container = Container::open(&path).unwrap();
        let info = SaveInfo::read(&container).unwrap();
        // SL Benfica: the club the save's human manager runs, and the club of the player this
        // project wrote an attribute for.
        let squad = read_club(&container, &info, 1487).unwrap();
        // The club field holds every team it runs, youth and loans included, so this is the
        // whole club rather than the eleven; a first-team-only view filters on `team_slot`.
        assert!(
            (10..300).contains(&squad.len()),
            "a club of {} players is not a club",
            squad.len()
        );
        assert!(squad.iter().all(|row| row.contains("\"club_uid\":1487")));
        assert!(squad.iter().any(|row| row.contains("Gianluca Prestianni")));
        // A club nobody plays for is an empty squad, not an error.
        assert!(read_club(&container, &info, 1).unwrap().is_empty());
    }
}
