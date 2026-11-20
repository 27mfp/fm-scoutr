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
//! decoder: those keys are absent from the JSON this module emits, not nulled.

use std::collections::HashMap;
use std::time::Instant;

use crate::clubs::{self, ClubIndex};
use crate::container::{Container, Error, Result};
use crate::info::{decode_date, Date, SaveInfo};
use crate::layouts::{PersonBlockLayout, PlayerRecordLayout};
use crate::scan::{
    closing_person_header, locate_name_pools, locate_player_records, player_layouts, NamePools,
    MISSING_REFERENCE,
};

const DAY_OF_YEAR_MASK: u32 = 0x1FF;
const TIME_SLOT_SHIFT: u32 = 9;
const EARLIEST_GAME_YEAR: u32 = 1901;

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

/// A player's personality profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Personality {
    pub values: [u8; 8],
}

/// One player trait: the label the reference gives its bit, and the raw bit number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraitCode {
    pub label: &'static str,
    pub code: u32,
}

/// A player record decoded from the save's game database.
///
/// Person fields stay None or empty when no person block validates. Loan, contract and
/// suspension fields are deliberately absent; they need the contract chain, a later reader.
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
}

/// What one validated person block contributes to a `Player`.
///
/// Crate-wide because a second reader decodes people who are not players: `staff.rs` needs the
/// same names, birth date and personality for a member of staff, off the same block.
pub(crate) struct PersonBlock {
    pub(crate) name: Option<String>,
    pub(crate) first_name: Option<String>,
    pub(crate) last_name: Option<String>,
    pub(crate) common_name: Option<String>,
    pub(crate) full_name: Option<String>,
    pub(crate) legal_name: Option<String>,
    pub(crate) birth_date: Option<Date>,
    pub(crate) age: Option<u32>,
    pub(crate) nation_id: Option<u32>,
    pub(crate) second_nation_ids: Vec<u32>,
    pub(crate) home_grown_nation_ids: Vec<u32>,
    pub(crate) home_grown_club_uids: Vec<Option<u32>>,
    pub(crate) home_grown_club_names: Vec<Option<String>>,
    pub(crate) personality: Personality,
    pub(crate) trait_bits: u64,
    pub(crate) traits: Vec<TraitCode>,
}

/// The 1-to-20 display scale: raw 1-100 maps to 1-20 by (raw + 2) / 5, floored at 1.
fn scale_attribute(raw: u8) -> u8 {
    ((raw as u32 + 2) / 5).max(1) as u8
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

/// The trait label per bit; unnamed bits read "unknown", the reference's UNKNOWN label.
const TRAIT_LABELS: [&str; 64] = [
    "runs_with_ball_down_left", // 0
    "runs_with_ball_down_right", // 1
    "runs_with_ball_through_centre", // 2
    "unknown",                    // 3
    "moves_into_channels",        // 4
    "gets_forward_whenever_possible", // 5
    "unknown",                    // 6
    "tries_killer_balls_often",   // 7
    "shoots_from_distance",       // 8
    "unknown",                    // 9
    "unknown",                    // 10
    "unknown",                    // 11
    "unknown",                    // 12
    "likes_to_try_to_beat_offside_trap", // 13
    "unknown",                    // 14
    "unknown",                    // 15
    "unknown",                    // 16
    "unknown",                    // 17
    "unknown",                    // 18
    "comes_deep_to_get_ball",     // 19
    "unknown",                    // 20
    "unknown",                    // 21
    "dictates_tempo",             // 22
    "unknown",                    // 23
    "unknown",                    // 24
    "unknown",                    // 25
    "unknown",                    // 26
    "knocks_ball_past_opponent",  // 27
    "unknown",                    // 28
    "unknown",                    // 29
    "unknown",                    // 30
    "unknown",                    // 31
    "unknown",                    // 32
    "unknown",                    // 33
    "avoids_using_weaker_foot",   // 34
    "unknown",                    // 35
    "unknown",                    // 36
    "dives_into_tackles",         // 37
    "unknown",                    // 38
    "unknown",                    // 39
    "unknown",                    // 40
    "unknown",                    // 41
    "unknown",                    // 42
    "tries_long_range_passes",    // 43
    "unknown",                    // 44
    "unknown",                    // 45
    "unknown",                    // 46
    "unknown",                    // 47
    "unknown",                    // 48
    "unknown",                    // 49
    "unknown",                    // 50
    "runs_with_ball_often",       // 51
    "unknown",                    // 52
    "unknown",                    // 53
    "unknown",                    // 54
    "unknown",                    // 55
    "unknown",                    // 56
    "unknown",                    // 57
    "unknown",                    // 58
    "crosses_early",              // 59
    "unknown",                    // 60
    "unknown",                    // 61
    "unknown",                    // 62
    "unknown",                    // 63
];

fn trait_codes(bits: u64) -> Vec<TraitCode> {
    let mut remaining = bits;
    let mut traits = Vec::new();
    while remaining != 0 {
        let lowest = remaining & remaining.wrapping_neg();
        let bit = lowest.trailing_zeros() as usize;
        traits.push(TraitCode {
            label: TRAIT_LABELS[bit],
            code: bit as u32,
        });
        remaining ^= lowest;
    }
    traits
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
    persons: &'a PersonBlockLayout,
    pools: &'a NamePools,
    clock: Date,
    clubs: &'a ClubIndex,
    teams: HashMap<u32, TeamFields>,
    second_nation_key: u32,
    home_grown_nation_key: u32,
    home_grown_club_key: u32,
}

impl<'a> PlayerDecoder<'a> {
    pub fn new(
        records: &'a PlayerRecordLayout,
        persons: &'a PersonBlockLayout,
        pools: &'a NamePools,
        clock: Date,
        clubs: &'a ClubIndex,
    ) -> Self {
        // A relation entry's kind and role are stored as one little-endian u16: kind in the
        // low byte, role in the high byte. The keys below are that pair read whole.
        let pair_key = |pair: (i64, i64)| (pair.1 as u32) << 8 | pair.0 as u32;
        PlayerDecoder {
            records,
            persons,
            pools,
            clock,
            clubs,
            teams: team_fields(clubs),
            second_nation_key: pair_key(persons.second_nation_pair),
            home_grown_nation_key: pair_key(persons.home_grown_nation_pair),
            home_grown_club_key: pair_key(persons.home_grown_club_pair),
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
        let layout = self.records;
        let base = record_offset as i64;
        let at = |offset: i64| (base + offset) as usize;
        let uid = u32_at(buf, at(layout.uid_offset))
            .ok_or_else(|| Error::Corrupt("game_db: a player record is truncated".into()))?;
        let pindex = u32_at(buf, at(layout.pindex_offset))
            .ok_or_else(|| Error::Corrupt("game_db: a player record is truncated".into()))?;
        let home_reputation =
            u16_at(buf, at(layout.home_reputation_offset)).unwrap_or(0) as u32;
        let current_reputation =
            u16_at(buf, at(layout.current_reputation_offset)).unwrap_or(0) as u32;
        let world_reputation =
            u16_at(buf, at(layout.world_reputation_offset)).unwrap_or(0) as u32;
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

        let ratings = &buf[at(layout.ratings_offset)..at(layout.ratings_offset) + layout.ratings_count as usize];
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

        let transfer_value_raw = u32_at(buf, at(layout.transfer_value_offset))
            .unwrap_or(MISSING_REFERENCE);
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
        let person = self.decode_person(
            buf,
            at(self.persons.window_start_offset),
            person_window_end,
        )?;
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
                None, None, None, None, None, None, None, None, None, Vec::new(), Vec::new(),
                Vec::new(), Vec::new(), None, None, Vec::new(),
            ),
        };

        Ok(Player {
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
        })
    }

    /// The validated person block inside `[window_start, window_end)`, or None.
    ///
    /// The block is found by its personality marker: a zero byte immediately followed by
    /// `personality_count` in-range bytes, looked for with word-at-a-time lane arithmetic
    /// so the (very common) zero bytes whose follower fails never cost a lane loop. Each
    /// marker is validated backwards from its birth word. Layouts that require a unique
    /// candidate (FM27) drop the person fields when a second block validates in the same
    /// window, rather than guess between two.
    ///
    /// Crate-wide because `staff.rs` decodes people who are not players off the same block.
    pub(crate) fn decode_person(
        &self,
        buf: &[u8],
        window_start: usize,
        window_end: usize,
    ) -> Result<Option<PersonBlock>> {
        let layout = self.persons;
        let zero_offset = layout.personality_offset_from_birth - 1;
        let search_start = window_start + zero_offset as usize;
        let (lowest, highest) = layout.personality_range;
        let count = layout.personality_count as usize;
        let lowest_byte = lowest as u8;
        let highest_byte = highest as u8;
        let mut selected: Option<PersonBlock> = None;
        let mut position = search_start.min(window_end);
        const BYTE_ONES: u64 = 0x0101_0101_0101_0101;
        const BYTE_HIGH_BITS: u64 = 0x8080_8080_8080_8080;
        let low_ones = lowest_byte as u64 * BYTE_ONES;
        let high_ones = (highest_byte as u64 + 1) * BYTE_ONES;
        // A candidate's zero byte sits right before its in-range lead byte; the zero of a
        // word's first lane can only come from the previous word's last lane.
        let mut prev_lane7_zero = false;
        while position + 8 <= window_end {
            let word = u64::from_le_bytes(buf[position..position + 8].try_into().expect("8 bytes"));
            let lifted = word | BYTE_HIGH_BITS;
            // Exact per-lane range arithmetic (see scan::lane_ge): the high-bit OR keeps
            // the lanes from borrowing, and OR-ing the word back restores the bytes at or
            // above 128 that the subtraction would under-report.
            let zeros = !(((lifted.wrapping_sub(BYTE_ONES)) | word) & BYTE_HIGH_BITS)
                & BYTE_HIGH_BITS;
            let in_range = (((lifted.wrapping_sub(low_ones)) | word) & BYTE_HIGH_BITS)
                & !(((lifted.wrapping_sub(high_ones)) | word) & BYTE_HIGH_BITS);
            let mut mask = in_range & ((zeros << 8) | (prev_lane7_zero as u64) << 7);
            while mask != 0 {
                let lead = position + (mask.trailing_zeros() >> 3) as usize;
                mask &= mask - 1;
                let zero_at = lead - 1;
                if zero_at + 1 + count > window_end {
                    continue;
                }
                if !buf[zero_at + 2..zero_at + 1 + count]
                    .iter()
                    .all(|&byte| byte >= lowest_byte && byte <= highest_byte)
                {
                    continue;
                }
                let birth = zero_at as i64 - zero_offset;
                match self.try_candidate(buf, birth as usize, window_end) {
                    Ok(None) => {}
                    Ok(Some(person)) => {
                        if layout.require_unique_candidate {
                            if selected.is_some() {
                                return Ok(None);
                            }
                            selected = Some(person);
                        } else {
                            return Ok(Some(person));
                        }
                    }
                    Err(error) => return Err(error),
                }
            }
            prev_lane7_zero = zeros & (1 << 63) != 0;
            position += 8;
        }
        let mut prev_byte_zero = prev_lane7_zero;
        while position < window_end {
            let lead_in_range = buf[position] >= lowest_byte && buf[position] <= highest_byte;
            if lead_in_range && prev_byte_zero {
                let zero_at = position - 1;
                if zero_at + 1 + count <= window_end
                    && buf[zero_at + 2..zero_at + 1 + count]
                        .iter()
                        .all(|&byte| byte >= lowest_byte && byte <= highest_byte)
                {
                    let birth = zero_at as i64 - zero_offset;
                    match self.try_candidate(buf, birth as usize, window_end) {
                        Ok(None) => {}
                        Ok(Some(person)) => {
                            if layout.require_unique_candidate {
                                if selected.is_some() {
                                    return Ok(None);
                                }
                                selected = Some(person);
                            } else {
                                return Ok(Some(person));
                            }
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
            prev_byte_zero = buf[position] == 0;
            position += 1;
        }
        Ok(selected)
    }

    /// The validated person block inside the window, for a block that may store a personality
    /// byte below the layout's range.
    ///
    /// The human manager's block holds such a byte, and the ordinary marker search is built
    /// around a range that excludes zero: its marker table maps a zero byte to the run's lead
    /// and nothing else, so a run whose first personality byte is zero can never match. This
    /// variant walks the window a byte at a time with `floor` as the lowest accepted value,
    /// exactly as the reference's floor search does. Only the search differs: each candidate
    /// is still validated backwards from its birth word and selected under the same
    /// uniqueness rule, so a layout that requires one candidate rejects two here too.
    pub(crate) fn decode_person_with_floor(
        &self,
        buf: &[u8],
        window_start: usize,
        window_end: usize,
        floor: u8,
    ) -> Result<Option<PersonBlock>> {
        let layout = self.persons;
        let zero_offset = layout.personality_offset_from_birth - 1;
        let search_start = window_start + zero_offset as usize;
        let highest_byte = layout.personality_range.1 as u8;
        let count = layout.personality_count as usize;
        if window_end < count + 1 {
            return Ok(None);
        }
        let last_start = window_end - count - 1;
        let mut selected: Option<PersonBlock> = None;
        for position in search_start..=last_start {
            if buf[position] != 0
                || !buf[position + 1..position + 1 + count]
                    .iter()
                    .all(|&byte| floor <= byte && byte <= highest_byte)
            {
                continue;
            }
            let birth = position as i64 - zero_offset;
            match self.try_candidate(buf, birth as usize, window_end) {
                Ok(None) => {}
                Ok(Some(person)) => {
                    if layout.require_unique_candidate {
                        if selected.is_some() {
                            return Ok(None);
                        }
                        selected = Some(person);
                    } else {
                        return Ok(Some(person));
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Ok(selected)
    }

    /// Validate one candidate block backwards from its birth word at `birth`.
    fn try_candidate(
        &self,
        buf: &[u8],
        birth: usize,
        window_end: usize,
    ) -> Result<Option<PersonBlock>> {
        let layout = self.persons;
        let Some(raw_birth_word) = u32_at(buf, birth) else {
            return Ok(None);
        };
        let packed = raw_birth_word & 0xFFFF;
        let year = raw_birth_word >> 16;
        if packed >> TIME_SLOT_SHIFT != 0 {
            return Ok(None);
        }
        let day_of_year = packed & DAY_OF_YEAR_MASK;
        if !(1..=366).contains(&day_of_year) {
            return Ok(None);
        }
        if !(EARLIEST_GAME_YEAR..=self.clock.year as u32).contains(&year) {
            return Ok(None);
        }
        let zero_region_at = birth + layout.date_zero_bytes_offset_from_birth as usize;
        let zero_count = layout.date_zero_bytes_count as usize;
        let Some(zero_region) = buf.get(zero_region_at..zero_region_at + zero_count) else {
            return Ok(None);
        };
        if zero_region.iter().any(|&byte| byte != 0) {
            return Ok(None);
        }

        // Legal-name length: the common (no legal name) case is a zero length word right
        // before the birth word; otherwise scan backwards for a word holding a plausible
        // length, which frames the block start.
        let Some(length_word_at) = birth.checked_sub(4) else {
            return Ok(None);
        };
        let Some(stored_length) = u32_at(buf, length_word_at) else {
            return Ok(None);
        };
        let legal_name_length = if stored_length == 0 {
            0
        } else {
            let mut found = None;
            for candidate in layout.legal_name_length_min..=layout.legal_name_length_max {
                let Some(at) = birth.checked_sub(4 + candidate as usize) else {
                    return Ok(None);
                };
                if u32_at(buf, at) == Some(candidate as u32) {
                    found = Some(candidate);
                    break;
                }
            }
            let Some(found) = found else {
                return Ok(None);
            };
            found as usize
        };

        let block_start = birth as i64 - layout.legal_name_offset_from_block_start
            - legal_name_length as i64;
        let name_block = block_start + layout.trait_bits_offset_from_block_start;
        if name_block < 0 {
            return Ok(None);
        }
        let name_block = name_block as usize;
        // The name block: q-8 (trait bits), then the first-name, surname and common-name
        // ids, each followed by its required zero byte.
        let Some(name_header) = buf.get(name_block..name_block + 23) else {
            return Ok(None);
        };
        let trait_bits = u64::from_le_bytes(name_header[0..8].try_into().expect("8 bytes"));
        let first_name_id = u32::from_le_bytes(name_header[8..12].try_into().expect("4 bytes"));
        let surname_id = u32::from_le_bytes(name_header[13..17].try_into().expect("4 bytes"));
        let common_name_id = u32::from_le_bytes(name_header[18..22].try_into().expect("4 bytes"));
        if name_header[12] != 0 || name_header[17] != 0 || name_header[22] != 0 {
            return Ok(None);
        }
        let name_id_limit = layout.name_id_limit as u32;
        if (first_name_id != MISSING_REFERENCE && first_name_id >= name_id_limit)
            || (surname_id != MISSING_REFERENCE && surname_id >= name_id_limit)
            || (common_name_id != MISSING_REFERENCE && common_name_id >= name_id_limit)
        {
            return Ok(None);
        }

        let birth_date = decode_date(buf, birth as u64);
        let age = birth_date.map(|birth_date| {
            self.clock.year as u32 - birth_date.year as u32
                - u32::from(
                    (self.clock.month, self.clock.day) < (birth_date.month, birth_date.day),
                )
        });

        let Some((nation_id, personality_bytes, present, relation_count)) =
            self.read_nation_personality(buf, birth, window_end)?
        else {
            return Ok(None);
        };
        let personality = Personality {
            values: personality_bytes.try_into().expect("the layout's personality count"),
        };

        let relations = if present == 0 || relation_count == 0 {
            Relations::EMPTY
        } else {
            self.read_relation_entries(buf, birth, relation_count as usize, window_end)?
        };

        let first_name = self.pools.first_names.name_at(buf, first_name_id)?;
        let last_name = self.pools.surnames.name_at(buf, surname_id)?;
        let common_name = if common_name_id == MISSING_REFERENCE {
            None
        } else {
            self.pools
                .common_names
                .name_at(buf, common_name_id)?
                .or(self.pools.first_names.name_at(buf, common_name_id)?)
                .or(self.pools.surnames.name_at(buf, common_name_id)?)
        };
        let legal_name = if legal_name_length == 0 {
            None
        } else {
            let start = block_start as usize + layout.legal_name_offset_from_block_start as usize;
            let Some(bytes) = buf.get(start..start + legal_name_length) else {
                return Ok(None);
            };
            let text = std::str::from_utf8(bytes).map_err(|_| {
                Error::Corrupt(format!(
                    "game_db: a legal name at offset {start} is not valid UTF-8"
                ))
            })?;
            Some(text.to_owned())
        };

        let joined_name = match (&first_name, &last_name) {
            (Some(first), Some(last)) => Some(format!("{first} {last}")),
            (Some(first), None) => Some(first.to_string()),
            (None, Some(last)) => Some(last.to_string()),
            (None, None) => None,
        };
        let full_name = match (&first_name, &last_name) {
            (Some(first), Some(last)) => Some(format!("{first} {last}")),
            _ => None,
        };
        let name = common_name
            .as_deref()
            .or(joined_name.as_deref())
            .or(legal_name.as_deref())
            .map(str::to_owned);

        Ok(Some(PersonBlock {
            name,
            first_name: first_name.map(str::to_owned),
            last_name: last_name.map(str::to_owned),
            common_name: common_name.map(str::to_owned),
            full_name,
            legal_name,
            birth_date,
            age,
            nation_id: Some(nation_id),
            second_nation_ids: relations.second_nation_ids,
            home_grown_nation_ids: relations.home_grown_nation_ids,
            home_grown_club_uids: relations.home_grown_club_uids,
            home_grown_club_names: relations.home_grown_club_names,
            personality,
            trait_bits,
            traits: trait_codes(trait_bits),
        }))
    }

    /// (nation_id, personality bytes, relation present, relation count).
    ///
    /// The fast path reads all four when the whole span fits the window; otherwise nation
    /// and personality are read directly (the marker search guarantees the personality run
    /// fits) and a relation header that runs past the window is an error, since a real
    /// block's relations would be cut off by the next record.
    fn read_nation_personality(
        &self,
        buf: &[u8],
        birth: usize,
        window_end: usize,
    ) -> Result<Option<(u32, [u8; 8], u8, u8)>> {
        let layout = self.persons;
        let nation_offset = layout.nation_id_offset_from_birth as usize;
        let personality_offset = layout.personality_offset_from_birth as usize;
        let personality_count = layout.personality_count as usize;
        let present_offset = layout.relation_present_offset_from_birth as usize;
        let count_offset = layout.relation_count_offset_from_birth as usize;
        // The fast path matches the reference's: one struct spanning nation through the
        // relation count byte fits the window when its size does, even if the span's tail
        // lies past window_end (the reads are bounded by the section, not the window).
        let struct_size = count_offset + 1 - nation_offset;
        if birth + struct_size <= window_end {
            let Some(nation_id) = u16_at(buf, birth + nation_offset) else {
                return Ok(None);
            };
            let Some(personality) = buf
                .get(birth + personality_offset..birth + personality_offset + personality_count)
            else {
                return Ok(None);
            };
            let Some(&present) = buf.get(birth + present_offset) else {
                return Ok(None);
            };
            let Some(&relation_count) = buf.get(birth + count_offset) else {
                return Ok(None);
            };
            return Ok(Some((
                nation_id as u32,
                personality.try_into().expect("the layout's personality count"),
                present,
                relation_count,
            )));
        }
        let nation_id = u16_at(buf, birth + nation_offset).unwrap_or(0) as u32;
        let personality = buf[birth + personality_offset..birth + personality_offset + personality_count]
            .try_into()
            .expect("the layout's personality count");
        let present_end = birth + present_offset + 1;
        if present_end > window_end {
            return Err(relation_overrun_error(present_end, window_end));
        }
        let present = buf[birth + present_offset];
        if present == 0 {
            return Ok(Some((nation_id, personality, 0, 0)));
        }
        let count_end = birth + count_offset + 1;
        if count_end > window_end {
            return Err(relation_overrun_error(count_end, window_end));
        }
        Ok(Some((
            nation_id,
            personality,
            present,
            buf[birth + count_offset],
        )))
    }

    /// The nation and club references of a relation list, each in list order and without
    /// repeats.
    ///
    /// A home-grown club reference is a save-local club index, which resolves through the
    /// club index; an index no club holds keeps its position as a None uid, so a caller can
    /// still see that the player is home grown there.
    fn read_relation_entries(
        &self,
        buf: &[u8],
        birth: usize,
        relation_count: usize,
        window_end: usize,
    ) -> Result<Relations> {
        let layout = self.persons;
        let entries_start = birth + layout.relation_entries_offset_from_birth as usize;
        let entries_end = entries_start + layout.relation_entry_bytes as usize * relation_count;
        if entries_end > window_end {
            return Err(relation_overrun_error(entries_end, window_end));
        }
        let kind_role_offset = layout.relation_kind_role_offset_in_entry as usize;
        let mut relations = Relations::EMPTY;
        for entry in 0..relation_count {
            let at = entries_start + entry * layout.relation_entry_bytes as usize;
            let referenced = u32_at(buf, at).unwrap_or(0);
            let kind_role = u16_at(buf, at + kind_role_offset).unwrap_or(0) as u32;
            if kind_role == self.second_nation_key {
                if !relations.second_nation_ids.contains(&referenced) {
                    relations.second_nation_ids.push(referenced);
                }
            } else if kind_role == self.home_grown_nation_key {
                if !relations.home_grown_nation_ids.contains(&referenced) {
                    relations.home_grown_nation_ids.push(referenced);
                }
            } else if kind_role == self.home_grown_club_key
                && !relations.seen_home_grown_club_indexes.contains(&referenced)
            {
                relations.seen_home_grown_club_indexes.push(referenced);
                let club_uid = self.clubs.club_uid_by_index(referenced);
                relations.home_grown_club_uids.push(club_uid);
                relations.home_grown_club_names.push(
                    club_uid
                        .and_then(|uid| self.clubs.club(uid))
                        .map(|club| club.name.clone()),
                );
            }
        }
        Ok(relations)
    }
}

/// What one relation list contributes to a player.
struct Relations {
    second_nation_ids: Vec<u32>,
    home_grown_nation_ids: Vec<u32>,
    home_grown_club_uids: Vec<Option<u32>>,
    home_grown_club_names: Vec<Option<String>>,
    /// The club indexes already seen, so the same club cannot be listed twice.
    seen_home_grown_club_indexes: Vec<u32>,
}

impl Relations {
    const EMPTY: Relations = Relations {
        second_nation_ids: Vec::new(),
        home_grown_nation_ids: Vec::new(),
        home_grown_club_uids: Vec::new(),
        home_grown_club_names: Vec::new(),
        seen_home_grown_club_indexes: Vec::new(),
    };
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
    pub decode_ms: f64,
}

/// Locate and decode every player of one save.
///
/// One `game_db` decompression serves the pools, the record scan, the club index and every
/// decode, which is why this takes an open container rather than a path. The club index is
/// built here rather than passed in because every club-side player field needs it, and half
/// the read would otherwise be spent decompressing the same section twice.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<PlayerTable> {
    let major = info
        .game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok());
    let Some((record_layout, person_layout, pool_layout)) = major.and_then(player_layouts) else {
        return Err(Error::Corrupt(format!(
            "{} is a game this reader carries no player layouts for",
            info.game
        )));
    };
    let Some(clock) = info.game_date else {
        return Err(Error::Corrupt(
            "the save's in-game date is unreadable, so person blocks and ages cannot be decoded"
                .into(),
        ));
    };
    let started = Instant::now();
    let club_layouts = clubs::club_layouts_for(info)?;
    let game_db = container.section("game_db")?;
    let section_loaded = Instant::now();
    let pools = locate_name_pools(&game_db, pool_layout)?;
    let records = locate_player_records(&game_db, pools.end_offset, record_layout)?;
    let located = Instant::now();
    let club_read = clubs::read_index(&game_db, &club_layouts)?;
    let clubs_built = Instant::now();
    let decoder = PlayerDecoder::new(
        record_layout,
        person_layout,
        &pools,
        clock,
        &club_read.index,
    );
    let mut players = Vec::with_capacity(records.record_offsets.len());
    let last_position = records.record_offsets.len() - 1;
    for (position, &record_offset) in records.record_offsets.iter().enumerate() {
        let window_end = if position < last_position {
            records.record_offsets[position + 1]
        } else {
            game_db.len() as u64
        };
        players.push(decoder.decode(
            &game_db,
            record_offset,
            window_end,
            position == last_position,
        )?);
    }
    let decoded = Instant::now();
    Ok(PlayerTable {
        players,
        markerless: records.markerless_count,
        layout: record_layout,
        section_ms: (section_loaded - started).as_secs_f64() * 1000.0,
        locate_ms: (located - section_loaded).as_secs_f64() * 1000.0,
        clubs_ms: (clubs_built - located).as_secs_f64() * 1000.0,
        decode_ms: (decoded - clubs_built).as_secs_f64() * 1000.0,
    })
}

impl PlayerTable {
    /// Every row's JSON line, in record offset order.
    pub fn json_lines(&self) -> Vec<String> {
        self.players
            .iter()
            .map(|player| player.json_line(self.layout))
            .collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        format!(
            "{} players ({} markerless) in {:.1} ms: locate {:.1} ms, club index {:.1} ms, \
             decode {:.1} ms (game_db section {:.1} ms)",
            self.players.len(),
            self.markerless,
            self.locate_ms + self.clubs_ms + self.decode_ms,
            self.locate_ms,
            self.clubs_ms,
            self.decode_ms,
            self.section_ms,
        )
    }
}

fn relation_overrun_error(needed_end: usize, window_end: usize) -> Error {
    Error::Corrupt(format!(
        "game_db: a player's relation list needs bytes up to offset {needed_end}, past the \
         record window ending at {window_end}"
    ))
}

impl Player {
    /// One JSON object per line, the same nested shape the reference
    /// `record_to_dict(record, json_ready=True)` produces. Fields that need the contract
    /// chain or suspensions are absent, not null.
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
        push_u32_list_field(&mut out, "home_grown_nation_ids", &self.home_grown_nation_ids);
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
        push_option_i32_field(&mut out, "potential_range_code", self.ability.potential_range_code);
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
        push_string_list_field(&mut out, "accomplished_positions", &self.accomplished_positions);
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
        push_attributes_field(&mut out, "raw_attributes", self.raw_attributes.values, layout);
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
        trim_trailing_comma(&mut out);
        out.push('}');
        out
    }
}

/// Remove the separator a field push leaves behind, before closing a group or the object.
fn trim_trailing_comma(out: &mut String) {
    if out.ends_with(',') {
        out.pop();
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

fn push_attributes_field(out: &mut String, name: &str, values: [u8; 52], layout: &PlayerRecordLayout) {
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
mod tests {
    use super::*;
    use crate::clubs::{Club, Team};
    use crate::layouts::fm27;

    fn synthetic_game_db(record_base: usize, with_marker: bool) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(fm27::NAME_POOLS.signature);
        buf.extend_from_slice(&2u32.to_le_bytes());
        for (id, name) in [(0u32, b"John".as_slice()), (1, b"Jane".as_slice())] {
            buf.extend_from_slice(&id.to_le_bytes());
            buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
            buf.extend_from_slice(name);
        }
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&5u32.to_le_bytes());
        buf.extend_from_slice(b"Smith");
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.resize(record_base, 0);
        buf.resize(record_base + 1024, 0);
        write_record(&mut buf, record_base);
        if !with_marker {
            buf[record_base + 102..record_base + 106].fill(0);
        }
        buf
    }

    fn write_record(buf: &mut [u8], base: usize) {
        let write_u16 = |buf: &mut [u8], at: usize, value: u16| {
            buf[at..at + 2].copy_from_slice(&value.to_le_bytes());
        };
        buf[base - 19..base + 122].fill(0);
        buf[base - 19..base - 15].copy_from_slice(&777u32.to_le_bytes());
        buf[base - 15..base - 11].copy_from_slice(&1000u32.to_le_bytes());
        buf[base - 11..base - 7].copy_from_slice(&1000u32.to_le_bytes());
        buf[base - 7] = 2;
        write_u16(buf, base - 6, 8000);
        write_u16(buf, base - 4, 9000);
        write_u16(buf, base - 2, 8500);
        write_u16(buf, base, 140);
        write_u16(buf, base + 2, 160);
        buf[base + 8] = 155;
        buf[base + 16..base + 20].copy_from_slice(&555u32.to_le_bytes());
        for (index, rating) in
            [20, 17, 15, 14, 18, 10, 11, 12, 13, 9, 8, 7, 6, 5, 4].into_iter().enumerate()
        {
            buf[base + 24 + index] = rating;
        }
        for (index, byte) in buf[base + 39..base + 93].iter_mut().enumerate() {
            *byte = (index as u8 % 40) + 1;
        }
        buf[base + 39 + 24] = 8;
        buf[base + 39 + 25] = 60;
        buf[base + 93..base + 97].copy_from_slice(&1500000u32.to_le_bytes());
        buf[base + 98..base + 102].copy_from_slice(&(60u32 | (2000u32 << 16)).to_le_bytes());
        buf[base + 102..base + 106].copy_from_slice(b"\x01\x00l\x07");
        write_u16(buf, base + 106, 9800);
        write_u16(buf, base + 110, 9900);
        buf[base + 121] = 181;
    }

    fn write_person_block(buf: &mut [u8], birth: usize, trait_bits: u64, with_relations: bool) {
        let name_block = birth - 27;
        buf[name_block..birth - 4].fill(0);
        buf[name_block..name_block + 8].copy_from_slice(&trait_bits.to_le_bytes());
        buf[name_block + 8..name_block + 12].copy_from_slice(&0u32.to_le_bytes());
        buf[name_block + 13..name_block + 17].copy_from_slice(&0u32.to_le_bytes());
        buf[name_block + 18..name_block + 22]
            .copy_from_slice(&MISSING_REFERENCE.to_le_bytes());
        buf[birth - 4..birth].copy_from_slice(&0u32.to_le_bytes());
        buf[birth..birth + 4].copy_from_slice(&(60u32 | (2000u32 << 16)).to_le_bytes());
        buf[birth + 15..birth + 22].fill(0);
        buf[birth + 14..birth + 16].copy_from_slice(&12u16.to_le_bytes());
        buf[birth + 22..birth + 30].copy_from_slice(&[10, 20, 5, 15, 16, 11, 13, 8]);
        if with_relations {
            buf[birth + 38] = 1;
            buf[birth + 39] = 3;
            // Entry 0: second nation 700, qualifier 15, sentinel 255.
            buf[birth + 40..birth + 44].copy_from_slice(&700u32.to_le_bytes());
            buf[birth + 50..birth + 52].copy_from_slice(&0x0908u16.to_le_bytes());
            buf[birth + 52] = 15;
            buf[birth + 55] = 255;
            // Entry 1: second nation 700 again (deduplicated).
            buf[birth + 56..birth + 60].copy_from_slice(&700u32.to_le_bytes());
            buf[birth + 66..birth + 68].copy_from_slice(&0x0908u16.to_le_bytes());
            buf[birth + 68] = 100;
            buf[birth + 71] = 255;
            // Entry 2: home-grown nation 800.
            buf[birth + 72..birth + 76].copy_from_slice(&800u32.to_le_bytes());
            buf[birth + 82..birth + 84].copy_from_slice(&0x4608u16.to_le_bytes());
            buf[birth + 84] = 15;
            buf[birth + 87] = 255;
            // Entry 3: home-grown club index 0, which resolves to club uid 555. Entry 4 is
            // the same index again, which the reference deduplicates.
            for entry in [3usize, 4] {
                let at = birth + 40 + entry * 16;
                buf[at..at + 4].copy_from_slice(&0u32.to_le_bytes());
                buf[at + 10..at + 12].copy_from_slice(&0x4801u16.to_le_bytes());
                buf[at + 12] = 15;
                buf[at + 15] = 255;
            }
            buf[birth + 39] = 5;
        } else {
            buf[birth + 38] = 0;
            buf[birth + 39] = 0;
        }
    }

    /// One club whose only team is 555, the team the synthetic player is registered with.
    fn test_clubs() -> ClubIndex {
        ClubIndex::for_tests(vec![Club {
            uid: 555,
            name: "Synthetic FC".into(),
            short_name: "Synthetic".into(),
            nation_id: Some(12),
            fa_nation_id: 12,
            city_id: Some(34),
            teams: vec![Team {
                team_id: 555,
                slot: 0,
                club_uid: 555,
                is_affiliate: false,
            }],
            parent_club_uid: None,
            parent_club_name: None,
            reputation: Some(4321),
            last_league_position: Some(7),
            unique_id: Some(99),
            gender: Some(0),
        }])
    }

    fn decoder<'a>(pools: &'a NamePools, clubs: &'a ClubIndex) -> PlayerDecoder<'a> {
        PlayerDecoder::new(
            &fm27::PLAYER_RECORDS,
            &fm27::PERSON_BLOCKS,
            pools,
            Date { year: 2026, month: 6, day: 15 },
            clubs,
        )
    }

    fn decode_synthetic(with_relations: bool) -> (Vec<u8>, Player) {
        let mut buf = synthetic_game_db(4096, true);
        write_person_block(&mut buf, 4096 + 200, 0b101, with_relations);
        let pools = crate::scan::locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        let records =
            crate::scan::locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS)
                .unwrap();
        assert_eq!(records.record_offsets.len(), 1);
        let clubs = test_clubs();
        let decoder = decoder(&pools, &clubs);
        let player = decoder
            .decode(&buf, records.record_offsets[0], buf.len() as u64, true)
            .unwrap();
        (buf, player)
    }

    #[test]
    fn a_synthetic_player_decodes_end_to_end() {
        let (buf, player) = decode_synthetic(true);
        let _ = &buf;
        assert_eq!(player.uid, 1000);
        assert_eq!(player.unique_id, None);
        assert_eq!(player.name.as_deref(), Some("John Smith"));
        assert_eq!(player.first_name.as_deref(), Some("John"));
        assert_eq!(player.last_name.as_deref(), Some("Smith"));
        assert_eq!(player.common_name, None);
        assert_eq!(player.full_name.as_deref(), Some("John Smith"));
        assert_eq!(player.legal_name, None);
        // Day 60 of the leap year 2000 is 29 February.
        assert_eq!(
            player.birth_date,
            Some(Date { year: 2000, month: 2, day: 29 })
        );
        assert_eq!(player.age, Some(26));
        assert_eq!(player.nation_id, Some(12));
        assert_eq!(player.second_nation_ids, vec![700]);
        assert_eq!(player.home_grown_nation_ids, vec![800]);
        assert_eq!(player.height_cm, 181);
        assert_eq!(
            player.ability,
            Ability { current: 140, potential: Some(160), potential_range_code: None }
        );
        assert_eq!(
            player.reputation,
            Reputation { bucket: 155, home: 8000, current: 9000, world: 8500 }
        );
        assert_eq!(player.home_grown_club_uids, vec![Some(555)]);
        assert_eq!(
            player.home_grown_club_names,
            vec![Some("Synthetic FC".to_owned())]
        );
        assert_eq!(player.team_id, Some(555));
        assert_eq!(player.club_uid, Some(555));
        assert_eq!(player.club_name.as_deref(), Some("Synthetic FC"));
        assert_eq!(player.club_short_name.as_deref(), Some("Synthetic"));
        assert_eq!(player.club_nation_id, Some(12));
        assert_eq!(player.club_fa_nation_id, Some(12));
        assert_eq!(player.club_reputation, Some(4321));
        assert_eq!(player.club_last_league_position, Some(7));
        assert_eq!(player.team_slot, Some(0));
        assert_eq!(player.team_club_uid, None);
        assert_eq!(player.team_club_name, None);
        assert_eq!(
            player.club_join_date,
            Some(Date { year: 2000, month: 2, day: 29 })
        );
        assert_eq!(player.natural_positions, vec!["GK", "DR"]);
        assert_eq!(player.accomplished_positions, vec!["SW", "DL"]);
        let personality = player.personality.unwrap();
        assert_eq!(personality.values, [10, 20, 5, 15, 16, 11, 13, 8]);
        assert_eq!(player.raw_left_foot, 8);
        assert_eq!(player.raw_right_foot, 60);
        assert_eq!(player.left_foot, 2); // (8 + 2) / 5
        assert_eq!(player.right_foot, 12); // (60 + 2) / 5
        assert_eq!(player.positions.values[0], 20);
        assert_eq!(player.transfer_value, Some(1500000));
        assert_eq!(player.transfer_value_state, "ok");
        assert_eq!(player.raw_condition, 9900);
        assert_eq!(player.raw_match_sharpness, 9800);
        assert_eq!(player.trait_bits, Some(0b101));
        assert_eq!(
            player.traits,
            vec![
                TraitCode { label: "runs_with_ball_down_left", code: 0 },
                TraitCode { label: "runs_with_ball_through_centre", code: 2 },
            ]
        );
    }

    #[test]
    fn the_json_line_matches_the_reference_shape() {
        let (_, player) = decode_synthetic(false);
        let json = player.json_line(&fm27::PLAYER_RECORDS);
        // Spot-check the exact reference key names, including absent out-of-scope keys.
        assert!(json.starts_with("{\"uid\":1000,\"unique_id\":null,"));
        assert!(json.contains("\"birth_date\":\"2000-02-29\""));
        assert!(json.contains("\"ability\":{\"current\":140,\"potential\":160,\"potential_range_code\":null}"));
        assert!(json.contains("\"transfer_value_state\":\"ok\""));
        assert!(json.contains("\"traits\":[\"runs_with_ball_down_left\",\"runs_with_ball_through_centre\"],\"traits_code\":[0,2],\"trait_bits\":5"));
        assert!(json.contains("\"personality\":{"));
        // This player's person block holds no relation list, so both lists are empty.
        assert!(json.contains("\"home_grown_nation_ids\":[],\"home_grown_club_uids\":[],\"home_grown_club_names\":[]"));
        assert!(json.contains(
            "\"club_uid\":555,\"club_name\":\"Synthetic FC\",\"club_short_name\":\"Synthetic\",\
             \"club_nation_id\":12,\"club_fa_nation_id\":12,\"club_reputation\":4321,\
             \"club_last_league_position\":7,\"team_id\":555,\"team_slot\":0,\
             \"team_club_uid\":null,\"team_club_name\":null"
        ));
        for key in [
            "on_loan",
            "loan_parent_club_uid",
            "loan_parent_club_name",
            "loan_start",
            "loan_end",
            "contract",
            "suspensions",
        ] {
            assert!(!json.contains(key), "out-of-scope key {key} leaked into the JSON");
        }
    }

    #[test]
    fn a_missing_person_block_leaves_person_fields_empty() {
        let buf = synthetic_game_db(4096, true);
        let pools = crate::scan::locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        let records =
            crate::scan::locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS)
                .unwrap();
        let clubs = test_clubs();
        let decoder = decoder(&pools, &clubs);
        let player = decoder
            .decode(&buf, records.record_offsets[0], buf.len() as u64, true)
            .unwrap();
        assert_eq!(player.name, None);
        assert!(player.home_grown_club_uids.is_empty());
        assert!(player.home_grown_club_names.is_empty());
        // The team id is independent of the person block, so the club join still holds.
        assert_eq!(player.club_uid, Some(555));
        assert_eq!(player.personality, None);
        assert_eq!(player.trait_bits, None);
        assert!(player.traits.is_empty());
        assert!(player.second_nation_ids.is_empty());
        let json = player.json_line(&fm27::PLAYER_RECORDS);
        assert!(json.contains("\"adaptability\":null,\"ambition\":null"));
        assert!(json.contains("\"trait_bits\":null"));
    }

    #[test]
    fn the_scale_table_rounds_the_reference_way() {
        assert_eq!(scale_attribute(0), 1);
        assert_eq!(scale_attribute(1), 1);
        assert_eq!(scale_attribute(2), 1);
        assert_eq!(scale_attribute(7), 1);
        assert_eq!(scale_attribute(8), 2);
        assert_eq!(scale_attribute(13), 3);
        assert_eq!(scale_attribute(100), 20);
        assert_eq!(scale_attribute(125), 25);
    }

    #[test]
    fn transfer_values_map_to_their_states() {
        assert_eq!(transfer_value(MISSING_REFERENCE, 300000000), (None, "unset"));
        assert_eq!(transfer_value(300000000, 300000000), (None, "placeholder"));
        assert_eq!(transfer_value(0, 300000000), (None, "zero"));
        assert_eq!(transfer_value(1500000, 300000000), (Some(1500000), "ok"));
    }

    #[test]
    fn positions_derive_best_first_and_keep_array_order_on_ties() {
        let ratings = [18, 18, 17, 15, 14, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
        let codes = &fm27::PLAYER_RECORDS.position_codes;
        let (natural, accomplished) = derived_positions(&ratings, codes);
        assert_eq!(natural, vec!["GK", "SW"]);
        assert_eq!(accomplished, vec!["DL", "DC"]);
    }

    #[test]
    fn trait_bits_decode_ascending_with_unknown_labels() {
        let traits = trait_codes(0b1010);
        assert_eq!(
            traits,
            vec![
                TraitCode { label: "runs_with_ball_down_right", code: 1 },
                TraitCode { label: "unknown", code: 3 },
            ]
        );
        assert!(trait_codes(0).is_empty());
    }

    #[test]
    fn a_negative_potential_ability_is_a_range_code() {
        let mut buf = synthetic_game_db(4096, true);
        buf[4096 + 2..4096 + 4].copy_from_slice(&(-8i16).to_le_bytes());
        let pools = crate::scan::locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        let records =
            crate::scan::locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS)
                .unwrap();
        let clubs = test_clubs();
        let decoder = decoder(&pools, &clubs);
        let player = decoder
            .decode(&buf, records.record_offsets[0], buf.len() as u64, true)
            .unwrap();
        assert_eq!(
            player.ability,
            Ability { current: 140, potential: None, potential_range_code: Some(-8) }
        );
        let json = player.json_line(&fm27::PLAYER_RECORDS);
        assert!(json.contains("\"potential\":null,\"potential_range_code\":-8"));
    }
}
