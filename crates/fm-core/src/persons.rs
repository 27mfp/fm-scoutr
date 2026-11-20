//! Shared decoding of names, dates, personality, traits and relations for players and staff.

use crate::clubs::ClubIndex;
use crate::container::{Error, Result};
use crate::info::{Date, decode_date};
use crate::layouts::PersonBlockLayout;
use crate::scan::{MISSING_REFERENCE, NamePools};

const DAY_OF_YEAR_MASK: u32 = 0x1FF;
const TIME_SLOT_SHIFT: u32 = 9;
const EARLIEST_GAME_YEAR: u32 = 1901;

fn u16_at(buf: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(buf: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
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

/// What one validated person block contributes to a `Player`.
pub(crate) struct PersonBlock {
    pub(crate) start_offset: i64,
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

/// The trait label per bit; unnamed bits read "unknown", the reference's UNKNOWN label.
const TRAIT_LABELS: [&str; 64] = [
    "runs_with_ball_down_left",          // 0
    "runs_with_ball_down_right",         // 1
    "runs_with_ball_through_centre",     // 2
    "unknown",                           // 3
    "moves_into_channels",               // 4
    "gets_forward_whenever_possible",    // 5
    "unknown",                           // 6
    "tries_killer_balls_often",          // 7
    "shoots_from_distance",              // 8
    "unknown",                           // 9
    "unknown",                           // 10
    "unknown",                           // 11
    "unknown",                           // 12
    "likes_to_try_to_beat_offside_trap", // 13
    "unknown",                           // 14
    "unknown",                           // 15
    "unknown",                           // 16
    "unknown",                           // 17
    "unknown",                           // 18
    "comes_deep_to_get_ball",            // 19
    "unknown",                           // 20
    "unknown",                           // 21
    "dictates_tempo",                    // 22
    "unknown",                           // 23
    "unknown",                           // 24
    "unknown",                           // 25
    "unknown",                           // 26
    "knocks_ball_past_opponent",         // 27
    "unknown",                           // 28
    "unknown",                           // 29
    "unknown",                           // 30
    "unknown",                           // 31
    "unknown",                           // 32
    "unknown",                           // 33
    "avoids_using_weaker_foot",          // 34
    "unknown",                           // 35
    "unknown",                           // 36
    "dives_into_tackles",                // 37
    "unknown",                           // 38
    "unknown",                           // 39
    "unknown",                           // 40
    "unknown",                           // 41
    "unknown",                           // 42
    "tries_long_range_passes",           // 43
    "unknown",                           // 44
    "unknown",                           // 45
    "unknown",                           // 46
    "unknown",                           // 47
    "unknown",                           // 48
    "unknown",                           // 49
    "unknown",                           // 50
    "runs_with_ball_often",              // 51
    "unknown",                           // 52
    "unknown",                           // 53
    "unknown",                           // 54
    "unknown",                           // 55
    "unknown",                           // 56
    "unknown",                           // 57
    "unknown",                           // 58
    "crosses_early",                     // 59
    "unknown",                           // 60
    "unknown",                           // 61
    "unknown",                           // 62
    "unknown",                           // 63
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

pub(crate) struct PersonDecoder<'a> {
    layout: &'a PersonBlockLayout,
    pools: &'a NamePools,
    clock: Date,
    clubs: &'a ClubIndex,
    second_nation_key: u32,
    home_grown_nation_key: u32,
    home_grown_club_key: u32,
}

impl<'a> PersonDecoder<'a> {
    pub(crate) fn new(
        layout: &'a PersonBlockLayout,
        pools: &'a NamePools,
        clock: Date,
        clubs: &'a ClubIndex,
    ) -> Self {
        // A relation stores kind in the low byte and role in the high byte.
        let pair_key = |pair: (i64, i64)| (pair.1 as u32) << 8 | pair.0 as u32;
        Self {
            layout,
            pools,
            clock,
            clubs,
            second_nation_key: pair_key(layout.second_nation_pair),
            home_grown_nation_key: pair_key(layout.home_grown_nation_pair),
            home_grown_club_key: pair_key(layout.home_grown_club_pair),
        }
    }

    /// The validated person block inside `[window_start, window_end)`, or None.
    ///
    /// The block is found by its personality marker: a zero byte immediately followed by
    /// `personality_count` in-range bytes, looked for with word-at-a-time lane arithmetic
    /// so the (very common) zero bytes whose follower fails never cost a lane loop. Each
    /// marker is validated backwards from its birth word. Layouts that require a unique
    /// candidate (FM27) drop the person fields when a second block validates in the same
    /// window, rather than guess between two.
    pub(crate) fn decode_person(
        &self,
        buf: &[u8],
        window_start: usize,
        window_end: usize,
    ) -> Result<Option<PersonBlock>> {
        let layout = self.layout;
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
            let zeros =
                !(((lifted.wrapping_sub(BYTE_ONES)) | word) & BYTE_HIGH_BITS) & BYTE_HIGH_BITS;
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

    /// The validated person block a caller has already framed the start of, or None.
    ///
    /// Nothing is searched for here, because the caller knows where its own person block
    /// begins: the legal-name length word sits at the layout's offset from the start, which
    /// frames the birth word, and the personality marker must then sit exactly where that birth
    /// word puts it. The block is validated backwards from the birth word like any other, and
    /// accepted only when the start it validates to is the one the caller framed, so a block
    /// that begins anywhere else is a different record and not this person.
    pub(crate) fn decode_at_start(&self, buf: &[u8], start: usize) -> Result<Option<PersonBlock>> {
        let layout = self.layout;
        let length_at = start as i64 + layout.legal_name_offset_from_block_start - 4;
        let Ok(length_at) = usize::try_from(length_at) else {
            return Ok(None);
        };
        let Some(stored_length) = u32_at(buf, length_at) else {
            return Ok(None);
        };
        if stored_length != 0
            && !(layout.legal_name_length_min..=layout.legal_name_length_max)
                .contains(&i64::from(stored_length))
        {
            return Ok(None);
        }
        let birth = length_at + 4 + stored_length as usize;
        // The marker needle: the zero byte, then the layout's count of in-range bytes.
        let zero_at = birth as i64 + layout.personality_offset_from_birth - 1;
        let Ok(zero_at) = usize::try_from(zero_at) else {
            return Ok(None);
        };
        let count = layout.personality_count as usize;
        let (lowest, highest) = layout.personality_range;
        if buf.get(zero_at) != Some(&0) {
            return Ok(None);
        }
        let Some(run) = buf.get(zero_at + 1..zero_at + 1 + count) else {
            return Ok(None);
        };
        if run
            .iter()
            .any(|&byte| byte < lowest as u8 || byte > highest as u8)
        {
            return Ok(None);
        }
        match self.try_candidate(buf, birth, buf.len())? {
            Some(person) if person.start_offset == start as i64 => Ok(Some(person)),
            _ => Ok(None),
        }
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
        let layout = self.layout;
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
        let layout = self.layout;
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

        let block_start =
            birth as i64 - layout.legal_name_offset_from_block_start - legal_name_length as i64;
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
            self.clock.year as u32
                - birth_date.year as u32
                - u32::from((self.clock.month, self.clock.day) < (birth_date.month, birth_date.day))
        });

        let Some((nation_id, personality_bytes, present, relation_count)) =
            self.read_nation_personality(buf, birth, window_end)?
        else {
            return Ok(None);
        };
        let personality = Personality {
            values: personality_bytes
                .try_into()
                .expect("the layout's personality count"),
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
            start_offset: block_start,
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
        let layout = self.layout;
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
            let Some(personality) =
                buf.get(birth + personality_offset..birth + personality_offset + personality_count)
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
                personality
                    .try_into()
                    .expect("the layout's personality count"),
                present,
                relation_count,
            )));
        }
        let nation_id = u16_at(buf, birth + nation_offset).unwrap_or(0) as u32;
        let personality = buf
            [birth + personality_offset..birth + personality_offset + personality_count]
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
        let layout = self.layout;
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

fn relation_overrun_error(needed_end: usize, window_end: usize) -> Error {
    Error::Corrupt(format!(
        "game_db: a player's relation list needs bytes up to offset {needed_end}, past the \
         record window ending at {window_end}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trait_bits_decode_ascending_with_unknown_labels() {
        let traits = trait_codes(0b1010);
        assert_eq!(
            traits,
            vec![
                TraitCode {
                    label: "runs_with_ball_down_right",
                    code: 1
                },
                TraitCode {
                    label: "unknown",
                    code: 3
                },
            ]
        );
        assert!(trait_codes(0).is_empty());
    }
}
