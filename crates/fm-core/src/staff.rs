//! The `staff` table: everyone a club employs who is not a player, one row per person per club.
//!
//! Ported from `fmsave`'s `readers/staff.py`, quirks included. The row set cannot be built
//! from one place, because a club's staff are named in two, so this reader works from both
//! ends and merges them:
//!
//! - **The club lists.** A club record holds three lists of people after its own team ids,
//!   which is why the club index now keeps each record's span and the offset where its team
//!   data ends. A list value is a person id plus one, and zero names nobody. The lists are
//!   taken only when all three end inside the record and every value is inside the layout's
//!   person range, so a stray count byte after a team list cannot invent staff; values that
//!   turn out to be player pindexes are dropped.
//! - **The contract records.** A fifth of the people a save employs are in no list at all —
//!   the human manager among them — so one filtered pass over the section finds every
//!   contract record whose selector is a person rather than a player. A record belongs to the
//!   person whose own header sits in front of it, and that header is what gives the person a
//!   uid: the record itself names no person.
//!
//! The two populations merge on (club, person). A person an affiliate side lists whose
//! contract is at that side's parent belongs to the parent, carrying the side that listed him
//! and its list numbers, the same rule a player on a B team follows; any other listed person
//! stands at the club that listed him. A person nobody lists is a row wherever his contract
//! is, and on FM27 a person who holds a club role with no contract — a board member, for one
//! — is a row at that role's club. An offer of a contract is **not** a row: the layout marks
//! where an offer's tag sits, and on FM26, which marks none, every record is read as a job.
//!
//! The pass skips records that fall inside a **closed** club record, since those bytes cannot
//! be a standalone person object. The final club's span is deliberately left searchable: it
//! ends at a scan margin rather than at a known closing header.
//!
//! A person's object holds his ability, the preferences a staff profile shows and the codes
//! beside them, at a fixed distance past a stored entry count. Nothing from that block ships
//! unless both abilities are inside the layout's range and the block's sentinel byte holds its
//! one value, since without that the position is not to be trusted; the same block decides
//! whether a header whose identity words differ is a staff header at all.
//!
//! The human manager is a row of his own. His object is laid out differently and runs to
//! megabytes, so he is located from the `humans` section and read inside his own object, whose
//! end is the closing header that carries his id. His personality block stores a byte below
//! the layout's range, which the ordinary marker search cannot see, so his block is searched
//! again with a floor once the ordinary search finds nothing.
//!
//! Three things here look like a player's and are not: `contract_e36` comes from the byte a
//! player's squad status is read from but takes values no label names, the three codes beside
//! it are unnamed tail fields, and `r4` is not the job — a club's staff screen ruled that out,
//! so it stays a raw number and the job comes from the person's record on FM27 only.
//!
//! Every `Staff` field is read here, so no JSON key is absent. The `staff-lists` table is a
//! separate one and is not built here.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::bytes::{byte_at, find_bytes, i16_at, rfind_bytes, slice, starts_with, u16_at, u32_at};
use crate::clubs::{self, ClubIndex};
use crate::container::{Container, Error, Result};
use crate::contracts::chain::{ChainRecord, ContractDecoder};
use crate::info::{Date, SaveInfo};
use crate::layouts::{
    fm26, fm27, ContractLayout, HumansLayout, PersonBlockLayout, StaffLayout, TeamListLayout,
};
use crate::players::{Ability, PersonBlock, Personality, PlayerDecoder};
use crate::scan::{
    closing_person_header, locate_name_pools, locate_player_records,
    player_layouts, PlayerRecords, MISSING_REFERENCE,
};

/// A list value and a chain selector are a person id plus one; zero names no person.
const ID_OFFSET: u32 = 1;

/// `Staff.UNKNOWN_KEYS`: the numeric fields one row carries, in the order the record exports
/// them. The ability-block keys come from the object and the contract keys from its record; a
/// key whose source did not read is absent, which the export shows as null, never as zero.
const UNKNOWN_KEYS: [&str; 27] = [
    "entry_count",
    "r4",
    "r5",
    "r6",
    "r7",
    "r8",
    "r9",
    "r10",
    "r11",
    "r12",
    "preference_slot_2",
    "preference_slot_4",
    "preference_slot_5",
    "preference_slot_7",
    "preference_slot_8",
    "preference_slot_12",
    "preference_slot_13",
    "preference_slot_16",
    "preference_slot_17",
    "preference_slot_18",
    "preference_slot_19",
    "preference_slot_20",
    "contract_e36",
    "contract_e37",
    "contract_e38",
    "contract_e39",
    "contract_type",
];

/// The position in [`UNKNOWN_KEYS`] of the first contract key.
const FIRST_CONTRACT_UNKNOWN_KEY: usize = 22;

/// `StaffAttributes`' fields other than `adaptability`, in declaration order. The layout names
/// them and gives their slots; this is the order the model exports them in, and every name
/// here is one the layout carries.
const ATTRIBUTE_NAMES: [&str; 21] = [
    "goalkeeping",
    "judging_player_ability",
    "judging_player_potential",
    "people_management",
    "motivating",
    "physiotherapy",
    "tactical_knowledge",
    "attacking",
    "defending",
    "fitness",
    "possession",
    "technical",
    "tactical",
    "analysing_data",
    "sports_science",
    "negotiating",
    "judging_staff_ability",
    "set_pieces",
    "authority",
    "working_with_youngsters",
    "determination",
];

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("game_db: {message}"))
}

/// The layouts the staff reader uses for one game edition.
#[derive(Debug, Clone, Copy)]
pub struct StaffLayouts {
    pub staff: &'static StaffLayout,
    pub contracts: &'static ContractLayout,
    pub person_blocks: &'static PersonBlockLayout,
    pub team_lists: &'static TeamListLayout,
    pub humans: &'static HumansLayout,
}

/// The staff layouts of a game edition, or None for an edition this reader does not carry.
pub fn staff_layouts(major: u16) -> Option<StaffLayouts> {
    match major {
        26 => Some(StaffLayouts {
            staff: &fm26::STAFF,
            contracts: &fm26::CONTRACTS,
            person_blocks: &fm26::PERSON_BLOCKS,
            team_lists: &fm26::TEAM_LISTS,
            humans: &fm26::HUMANS,
        }),
        27 => Some(StaffLayouts {
            staff: &fm27::STAFF,
            contracts: &fm27::CONTRACTS,
            person_blocks: &fm27::PERSON_BLOCKS,
            team_lists: &fm27::TEAM_LISTS,
            humans: &fm27::HUMANS,
        }),
        _ => None,
    }
}

/// The staff layouts of the save's game, or the error `fm` reports when it carries none.
pub fn staff_layouts_for(info: &SaveInfo) -> Result<StaffLayouts> {
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(staff_layouts)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no staff layouts for",
                info.game
            ))
        })
}

/// The first human manager's selector (person id plus one) from the `humans` section.
///
/// None means the save lists no human manager, or stores no person id for him.
fn first_human_selector(humans: &[u8], layout: &HumansLayout) -> Result<Option<u32>> {
    let count = u16_at(humans, layout.human_count_offset).ok_or_else(|| {
        Error::Corrupt("humans: the section ends before the human count".into())
    })?;
    if count == 0 {
        return Ok(None);
    }
    let selector = u32_at(humans, layout.first_selector_offset).ok_or_else(|| {
        Error::Corrupt("humans: the section ends before the first human's selector".into())
    })?;
    Ok((selector != 0 && selector != MISSING_REFERENCE).then_some(selector))
}

/// The uid and object kind of a sound person header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeaderValues {
    uid: u32,
    kind: u8,
}

/// The bytes a header spans, from the layout so a moved field cannot read past it.
fn header_extent(layout: &StaffLayout) -> i64 {
    layout.kind_offset + 1
}

/// (uid, object kind) of a sound header at `header`, or None when it is not one.
///
/// Ordinary headers repeat the uid, and both identity words must be nonzero and not the
/// missing-reference word. An allocated staff header whose identity words differ also needs
/// its object kind and a complete ability block to match, and `read_block` is what tells the
/// human-header search to accept such a header on its identity words alone, the way the
/// reference does when it passes no layout there.
fn header_values(
    game_db: &[u8],
    header: i64,
    layout: &StaffLayout,
    read_block: bool,
) -> Option<HeaderValues> {
    if header < 0 || header + header_extent(layout) > game_db.len() as i64 {
        return None;
    }
    let uid = u32_at(game_db, header + layout.uid_offset)?;
    let uid_copy = u32_at(game_db, header + layout.uid_copy_offset)?;
    let kind = byte_at(game_db, header + layout.kind_offset)?;
    if uid == 0
        || uid == MISSING_REFERENCE
        || uid_copy == 0
        || uid_copy == MISSING_REFERENCE
    {
        return None;
    }
    if uid != uid_copy {
        if !read_block
            || (uid as i64) < layout.allocated_uid_minimum
            || kind as i64 != layout.staff_kind
        {
            return None;
        }
        // The code set is the set observed, not a closed one, so a code outside it cannot
        // rule out a header: only the block's own range checks can.
        let (block, slots_ok, _codes_ok, further_ok) = read_ability_block(game_db, header, layout);
        if block.is_none() || !(slots_ok && further_ok) {
            return None;
        }
    }
    Some(HeaderValues { uid, kind })
}

/// What one staff object's ability block holds, once its signature has read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AbilityBlock {
    current: u32,
    potential: u32,
    entry_count: u8,
    /// The byte once thought to be the job; it ships raw as `unknown["r4"]`.
    r4: u8,
    codes: Vec<u8>,
    preferences: Vec<u8>,
    /// The 26 bytes after the block's preference slots, some of which carry named ratings.
    further: Vec<u8>,
}

/// (block, preference slots in range, codes in set, further bytes in range).
///
/// The block sits a fixed distance past the entry list, whose length the header stores, and
/// is read only when both abilities are inside the layout's range and the sentinel byte holds
/// its one value; otherwise nothing read from it ships and the three shares count as failures.
/// A header near the end of the section has no room for an object, which is the no-block case,
/// exactly as a block running past the section is.
fn read_ability_block(
    game_db: &[u8],
    header: i64,
    layout: &StaffLayout,
) -> (Option<AbilityBlock>, bool, bool, bool) {
    let section_end = game_db.len() as i64;
    let entry_count_offset = header + layout.entry_count_offset;
    if entry_count_offset < 0 || entry_count_offset >= section_end {
        return (None, false, false, false);
    }
    let entry_count = game_db[entry_count_offset as usize] as i64;
    let ability_at = header + layout.ability_base_offset + layout.entry_bytes * entry_count;
    let further_at = ability_at + layout.block_40_offset;
    let block_end = further_at + layout.block_40_count;
    if ability_at < 0 || block_end > section_end {
        return (None, false, false, false);
    }
    let current = u16_at(game_db, ability_at + layout.current_ability_offset);
    let potential = i16_at(game_db, ability_at + layout.potential_ability_offset);
    let sentinel = byte_at(game_db, ability_at + layout.sentinel_offset);
    let preferences = slice(
        game_db,
        ability_at + layout.preferences_offset,
        ability_at + layout.preferences_offset + layout.preference_count,
    );
    let codes = slice(
        game_db,
        ability_at + layout.codes_offset,
        ability_at + layout.codes_offset + layout.code_count,
    );
    let further = slice(game_db, further_at, block_end);
    let (
        Some(current),
        Some(potential),
        Some(sentinel),
        Some(preferences),
        Some(codes),
        Some(further),
    ) = (current, potential, sentinel, preferences, codes, further)
    else {
        return (None, false, false, false);
    };

    let (lowest_preference, highest_preference) = layout.preference_range;
    let slots_in_range = layout.range_checked_preference_slots.iter().all(|&slot| {
        let value = preferences[slot as usize] as i64;
        (lowest_preference <= value && value <= highest_preference)
            || layout
                .preference_slot_sentinels
                .iter()
                .any(|&(sentinel_slot, sentinel_value)| {
                    sentinel_slot == slot && sentinel_value == value
                })
    });
    let codes_in_set = codes
        .iter()
        .all(|&code| layout.code_set.contains(&(code as i64)))
        || (layout.unset_code_list_allowed && codes.iter().all(|&code| code == 0));
    let (lowest_further, highest_further) = layout.block_40_range;
    let further_in_range = further
        .iter()
        .all(|&value| lowest_further <= value as i64 && (value as i64) <= highest_further);

    let (lowest_ability, highest_ability) = layout.ability_range;
    let in_ability_range = |value: i64| lowest_ability <= value && value <= highest_ability;
    if !(in_ability_range(current as i64)
        && in_ability_range(potential as i64)
        && sentinel as i64 == layout.sentinel_value)
    {
        return (None, slots_in_range, codes_in_set, further_in_range);
    }
    (
        Some(AbilityBlock {
            current: current as u32,
            potential: potential as u32,
            entry_count: entry_count as u8,
            r4: byte_at(game_db, ability_at + layout.r4_offset).unwrap_or(0),
            codes: codes.to_vec(),
            preferences: preferences.to_vec(),
            further: further.to_vec(),
        }),
        slots_in_range,
        codes_in_set,
        further_in_range,
    )
}

/// The named preferences of one block, in the order `StaffPreferences` declares them.
///
/// The names are the model's, because they are the exported keys; the layout says which slot
/// of the block holds each of them.
fn named_preferences(block: &AbilityBlock, layout: &StaffLayout) -> Vec<(&'static str, u32)> {
    PREFERENCE_NAMES
        .into_iter()
        .map(|name| {
            let slot = layout
                .named_preference_slots
                .iter()
                .find(|(layout_name, _)| *layout_name == name)
                .map(|&(_, slot)| slot)
                .unwrap_or(0);
            (name, block.preferences[slot as usize] as u32)
        })
        .collect()
}

/// The bytes a selector and the team id after it span, which every chain pattern bounds.
const SELECTOR_TEAM_BYTES: i64 = 8;

/// Whether the bytes at a selector and at a team id read as in-range ids.
///
/// The reference builds this as a byte class per field: each word's third byte is at most the
/// high byte of its layout bound and its fourth byte is zero, which keeps a person id and a
/// team id from matching at arbitrary offsets.
fn selector_team_in_range(
    game_db: &[u8],
    selector_at: i64,
    team_at: i64,
    selector_high_maximum: i64,
    team_high_maximum: i64,
) -> bool {
    let selector_second = byte_at(game_db, selector_at + 2);
    let selector_third = byte_at(game_db, selector_at + 3);
    let team_second = byte_at(game_db, team_at + 2);
    let team_third = byte_at(game_db, team_at + 3);
    let (Some(selector_second), Some(selector_third), Some(team_second), Some(team_third)) =
        (selector_second, selector_third, team_second, team_third)
    else {
        return false;
    };
    selector_second as i64 <= selector_high_maximum
        && selector_third == 0
        && team_second as i64 <= team_high_maximum
        && team_third == 0
}

/// How selective the contract-record pass is, and the byte bounds it needs.
struct DiscoveryPattern {
    tag: Vec<u8>,
    /// Where the selector sits from the tag.
    selector_offset: i64,
    team_id_offset: i64,
    selector_high_maximum: i64,
    team_high_maximum: i64,
    /// The bytes a match spans, so a match's own tail is never searched again.
    length: i64,
}

impl DiscoveryPattern {
    /// The pattern of the filtered pass: the chain tag, then a selector and a team id in
    /// range. A person id is far below the third byte of its word and a team id below the
    /// third byte of its own, so four of the eight bytes after the tag are bounded.
    fn new(layouts: &StaffLayouts) -> Result<Self> {
        let selector_offset = layouts.contracts.selector_offset;
        let team_id_offset = layouts.contracts.team_id_offset;
        if team_id_offset != selector_offset + 4 {
            return Err(layout_mismatch(
                "the contract layout's team id must follow its selector",
            ));
        }
        let tag = layouts.contracts.tag;
        let lead_bytes = selector_offset - tag.len() as i64;
        if lead_bytes < 0 {
            return Err(layout_mismatch(
                "the contract layout's selector must leave room for its tag",
            ));
        }
        Ok(Self {
            tag: tag.to_vec(),
            selector_offset,
            team_id_offset,
            selector_high_maximum: layouts.staff.discovery_selector_maximum >> 16,
            team_high_maximum: layouts.team_lists.team_id_range.1 >> 16,
            length: selector_offset + SELECTOR_TEAM_BYTES,
        })
    }

    fn matches(&self, game_db: &[u8], tag_offset: i64) -> bool {
        tag_offset + self.length <= game_db.len() as i64
            && selector_team_in_range(
                game_db,
                tag_offset + self.selector_offset,
                tag_offset + self.team_id_offset,
                self.selector_high_maximum,
                self.team_high_maximum,
            )
    }
}

/// What the contract-record pass found, and what it counted.
struct Discovery {
    /// Each person's own records as (tag offset, record), in file order.
    records_by_person: HashMap<u32, Vec<(i64, ChainRecord)>>,
    /// The header the search behind each person's first record found.
    header_by_person: HashMap<u32, i64>,
    hits: u64,
    untailed_hits: u64,
    club_record_hits: u64,
    unowned_tailed_hits: u64,
    owned_records: u64,
    non_staff_tailed_hits: u64,
    offer_records: u64,
}

/// The club spans that a contract record may not sit inside.
///
/// A next accepted club header closes each of these spans, so bytes inside one cannot be a
/// standalone person object. The final span ends at a scan margin rather than at a known
/// closing header, so it stays searchable.
fn closed_club_spans(club_index: &ClubIndex) -> &[clubs::ClubSpan] {
    let spans = &club_index.record_spans;
    if spans.is_empty() {
        spans
    } else {
        &spans[..spans.len() - 1]
    }
}

/// Whether `offset` lies inside a closed club span, advancing `position` past the spans
/// before it. Their starts ascend, so one pass over the section can walk them once.
fn inside_closed_club(
    closed_spans: &[clubs::ClubSpan],
    position: &mut usize,
    offset: i64,
) -> bool {
    while *position < closed_spans.len() && closed_spans[*position].record_end <= offset {
        *position += 1;
    }
    *position < closed_spans.len() && closed_spans[*position].record_start <= offset
}

/// The offset of a person's own header behind one of his contract records, or None.
///
/// The record lies inside his object, so his header is the nearest sound staff header with his
/// id in front of the tag. The furthest a record measured sits from its header is 8,161 bytes,
/// well inside the layout's search window.
fn locate_contracted_header(
    game_db: &[u8],
    person_id: u32,
    tag_offset: i64,
    layout: &StaffLayout,
) -> Option<i64> {
    contract_header_with_kind(game_db, person_id, tag_offset, layout, &[layout.staff_kind])
}

/// The nearest sound header with `person_id` behind a tag whose object kind is one of `kinds`.
fn contract_header_with_kind(
    game_db: &[u8],
    person_id: u32,
    tag_offset: i64,
    layout: &StaffLayout,
    kinds: &[i64],
) -> Option<i64> {
    let needle = person_id.to_le_bytes();
    let search_start = (tag_offset - layout.contract_header_search_bytes).max(0);
    let mut search_end = tag_offset;
    while let Some(hit) = rfind_bytes(game_db, &needle, search_start, search_end) {
        if let Some(values) = header_values(game_db, hit, layout, true)
            && kinds.contains(&(values.kind as i64))
        {
            return Some(hit);
        }
        // The end is exclusive, so this still reaches a hit that overlaps the one just tried.
        search_end = hit + 3;
    }
    None
}

/// Whether `person_id` is one of the save's player pindexes, which a list value may name.
fn is_player_pindex(pindexes: &HashSet<u32>, value: u32) -> bool {
    pindexes.contains(&value)
}

/// [start, end) between the player records whose pindexes bracket `person_id`.
///
/// Person ids rise with offset, and the player scan's pindexes are strictly ascending in
/// record order, so the two players either side of an id bound where his object can be.
fn bracket_window(
    game_db: &[u8],
    person_id: u32,
    player_records: &PlayerRecords,
    pindex_offset: i64,
) -> (i64, i64) {
    let position = player_records
        .pindexes
        .partition_point(|&pindex| pindex < person_id);
    let window_start = if position == 0 {
        0
    } else {
        player_records.record_offsets[position - 1] as i64
    };
    let window_end = if position < player_records.record_offsets.len() {
        player_records.record_offsets[position] as i64 + pindex_offset
    } else {
        game_db.len() as i64
    };
    (window_start, window_end.max(window_start))
}

/// The header of a person no contract record points at, or Err when two offsets qualify.
fn locate_listed_header(
    game_db: &[u8],
    person_id: u32,
    player_records: &PlayerRecords,
    layout: &StaffLayout,
    pindex_offset: i64,
) -> Result<Option<i64>> {
    let (window_start, window_end) =
        bracket_window(game_db, person_id, player_records, pindex_offset);
    let needle = person_id.to_le_bytes();
    let mut located: Option<i64> = None;
    let mut hit = find_bytes(game_db, &needle, window_start, window_end);
    while let Some(at) = hit {
        if let Some(values) = header_values(game_db, at, layout, true)
            && values.kind as i64 == layout.staff_kind
        {
            if located.is_some() {
                return Err(Error::Corrupt(format!(
                    "game_db: person {person_id} has more than one staff header between the \
                     player records that bracket him"
                )));
            }
            located = Some(at);
        }
        hit = find_bytes(game_db, &needle, at + 1, window_end);
    }
    Ok(located)
}

/// The human manager's own header, or None when the section holds no such object.
///
/// His object carries its own kind byte and is megabytes long, so it is found by his id rather
/// than by any window: the first sound header of that kind carrying it is his.
fn locate_human_header(game_db: &[u8], selector: u32, layout: &StaffLayout) -> Option<i64> {
    let needle = (selector - ID_OFFSET).to_le_bytes();
    let mut hit = find_bytes(game_db, &needle, 0, game_db.len() as i64);
    while let Some(at) = hit {
        if let Some(values) = header_values(game_db, at, layout, false)
            && values.kind as i64 == layout.human_kind
        {
            return Some(at);
        }
        hit = find_bytes(game_db, &needle, at + 1, game_db.len() as i64);
    }
    None
}

/// Every contract record a person who is not a player owns, from one filtered pass.
fn discover_contracts(
    game_db: &[u8],
    pindexes: &HashSet<u32>,
    human_selector: Option<u32>,
    decoder: &ContractDecoder,
    layouts: &StaffLayouts,
    club_index: &ClubIndex,
) -> Result<Discovery> {
    let pattern = DiscoveryPattern::new(layouts)?;
    let staff_layout = layouts.staff;
    let selector_offset = layouts.contracts.selector_offset;
    let closed_spans = closed_club_spans(club_index);
    let section_end = game_db.len() as i64;
    let mut discovery = Discovery {
        records_by_person: HashMap::new(),
        header_by_person: HashMap::new(),
        hits: 0,
        untailed_hits: 0,
        club_record_hits: 0,
        unowned_tailed_hits: 0,
        owned_records: 0,
        non_staff_tailed_hits: 0,
        offer_records: 0,
    };
    let mut club_position = 0usize;
    let mut search_from = 0i64;
    loop {
        let Some(tag_offset) = find_bytes(game_db, &pattern.tag, search_from, section_end) else {
            break;
        };
        if !pattern.matches(game_db, tag_offset) {
            search_from = tag_offset + 1;
            continue;
        }
        // The next search starts past the whole match, which is what a regex pass over the
        // section does; a tag inside a match is never reported on its own.
        search_from = tag_offset + pattern.length;
        discovery.hits += 1;
        if inside_closed_club(closed_spans, &mut club_position, tag_offset) {
            discovery.club_record_hits += 1;
            continue;
        }
        let Some(selector) = u32_at(game_db, tag_offset + selector_offset) else {
            continue;
        };
        if selector == 0 || Some(selector) == human_selector {
            continue;
        }
        let person_id = selector - ID_OFFSET;
        if is_player_pindex(pindexes, person_id) {
            continue;
        }
        let record = decoder.decode_chain_record(game_db, tag_offset)?;
        if !record.has_terms() {
            discovery.untailed_hits += 1;
            continue;
        }
        if staff_layout
            .offer_marker_offset
            .is_some_and(|offset| {
                starts_with(game_db, &pattern.tag, tag_offset + selector_offset + offset)
            })
        {
            discovery.offer_records += 1;
            continue;
        }
        if !discovery.records_by_person.contains_key(&person_id) {
            let Some(header) =
                locate_contracted_header(game_db, person_id, tag_offset, staff_layout)
            else {
                if !staff_layout.non_staff_contract_kinds.is_empty()
                    && contract_header_with_kind(
                        game_db,
                        person_id,
                        tag_offset,
                        staff_layout,
                        staff_layout.non_staff_contract_kinds,
                    )
                    .is_some()
                {
                    discovery.non_staff_tailed_hits += 1;
                    continue;
                }
                discovery.unowned_tailed_hits += 1;
                continue;
            };
            discovery.header_by_person.insert(person_id, header);
            discovery.records_by_person.insert(person_id, Vec::new());
        }
        discovery
            .records_by_person
            .get_mut(&person_id)
            .expect("the person's record list was just inserted")
            .push((tag_offset, record));
        discovery.owned_records += 1;
    }
    Ok(discovery)
}

/// A club role held with no contract: its record's tag offset, team id and job code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NoContractRole {
    team_id: u32,
    job_code: Option<u8>,
}

/// What the pass for roles held with no contract found.
struct NoContractRoles {
    /// (club uid, person id) to the role's record.
    roles: HashMap<(u32, u32), NoContractRole>,
    header_by_person: HashMap<u32, i64>,
}

impl NoContractRoles {
    fn empty() -> Self {
        Self {
            roles: HashMap::new(),
            header_by_person: HashMap::new(),
        }
    }
}

/// The job code a record stores past its selector, or None where the layout reads none.
fn job_code(game_db: &[u8], selector_at: i64, layout: &StaffLayout) -> Option<u8> {
    let job_offset = layout.job_offset?;
    byte_at(game_db, selector_at + job_offset)
}

/// Every club role a person who is not a player holds with no contract, from one pass.
///
/// The pattern is the contract tag, the layout's lead bytes, then a selector and a team id
/// bounded exactly as the contract pass bounds its own. A record belongs to a person only when
/// its team id resolves to a club and his own header sits in front of it; a person holding two
/// such roles at one club keeps the first in file order.
fn discover_no_contract_roles(
    game_db: &[u8],
    pindexes: &HashSet<u32>,
    human_selector: Option<u32>,
    decoder: &ContractDecoder,
    layouts: &StaffLayouts,
    club_index: &ClubIndex,
) -> Result<NoContractRoles> {
    let staff_layout = layouts.staff;
    let Some(selector_offset) = staff_layout.no_contract_selector_offset else {
        return Ok(NoContractRoles::empty());
    };
    let tag = layouts.contracts.tag;
    let lead = staff_layout.no_contract_lead;
    let gap = selector_offset - tag.len() as i64 - lead.len() as i64;
    if gap < 0 {
        return Err(layout_mismatch(
            "the staff layout's role selector must leave room for its tag and lead bytes",
        ));
    }
    let length = selector_offset + SELECTOR_TEAM_BYTES;
    let lead_offset = tag.len() as i64 + gap;
    let selector_high_maximum = staff_layout.discovery_selector_maximum >> 16;
    let team_high_maximum = layouts.team_lists.team_id_range.1 >> 16;
    let closed_spans = closed_club_spans(club_index);
    let section_end = game_db.len() as i64;
    let mut roles = NoContractRoles::empty();
    let mut club_position = 0usize;
    let mut search_from = 0i64;
    loop {
        let Some(tag_offset) = find_bytes(game_db, tag, search_from, section_end) else {
            break;
        };
        if tag_offset + length > section_end
            || !starts_with(game_db, lead, tag_offset + lead_offset)
            || !selector_team_in_range(
                game_db,
                tag_offset + selector_offset,
                tag_offset + selector_offset + 4,
                selector_high_maximum,
                team_high_maximum,
            )
        {
            search_from = tag_offset + 1;
            continue;
        }
        search_from = tag_offset + length;
        if inside_closed_club(closed_spans, &mut club_position, tag_offset) {
            continue;
        }
        let selector_at = tag_offset + selector_offset;
        let Some(selector) = u32_at(game_db, selector_at) else {
            continue;
        };
        let Some(team_id) = u32_at(game_db, selector_at + 4) else {
            continue;
        };
        if selector == 0 || Some(selector) == human_selector {
            continue;
        }
        let person_id = selector - ID_OFFSET;
        if is_player_pindex(pindexes, person_id) {
            continue;
        }
        let Some(club_uid) = decoder.club_uid(team_id) else {
            continue;
        };
        if roles.roles.contains_key(&(club_uid, person_id)) {
            continue;
        }
        if !roles.header_by_person.contains_key(&person_id) {
            let Some(header) =
                locate_contracted_header(game_db, person_id, tag_offset, staff_layout)
            else {
                continue;
            };
            roles.header_by_person.insert(person_id, header);
        }
        roles.roles.insert(
            (club_uid, person_id),
            NoContractRole {
                team_id,
                job_code: job_code(game_db, selector_at, staff_layout),
            },
        );
    }
    Ok(roles)
}

/// What one pass over the club records' staff lists counted.
#[derive(Debug, Default, Clone, Copy)]
struct ListCounts {
    clubs_checked: u64,
    clubs_lists_fit: u64,
    list_values: u64,
    player_values_in_lists: u64,
    unset_list_values: u64,
}

/// One club's stored staff lists, or None when they do not fit the club's own record.
///
/// A club record holds its affiliated-team ids and then exactly `list_count` lists.
/// Whatever follows them is other data and is never read as one more. A club's lists are
/// taken only when all of them end inside the record and every value is inside the layout's
/// person range or is zero, which names no person.
fn parse_staff_lists(
    game_db: &[u8],
    team_list_end: i64,
    record_end: i64,
    layout: &StaffLayout,
) -> Option<Vec<Vec<u32>>> {
    if team_list_end < 0 || team_list_end >= record_end || team_list_end >= game_db.len() as i64 {
        return None;
    }
    let count_bytes = layout.list_count_bytes;
    if count_bytes != 1 && count_bytes != 2 {
        return None;
    }
    let affiliate_count = byte_at(game_db, team_list_end)? as i64;
    let mut cursor = team_list_end + 1 + 4 * affiliate_count;
    let (lowest_value, highest_value) = layout.list_value_range;
    let mut stored: Vec<Vec<u32>> = Vec::with_capacity(layout.list_count as usize);
    for _ in 0..layout.list_count {
        if cursor + count_bytes > record_end {
            break;
        }
        let value_count = if count_bytes == 1 {
            byte_at(game_db, cursor)? as i64
        } else {
            u16_at(game_db, cursor)? as i64
        };
        cursor += count_bytes;
        let values_end = cursor + 4 * value_count;
        if values_end > record_end {
            break;
        }
        let mut values = Vec::with_capacity(value_count as usize);
        while cursor < values_end {
            values.push(u32_at(game_db, cursor)?);
            cursor += 4;
        }
        stored.push(values);
    }
    if stored.len() != layout.list_count as usize {
        return None;
    }
    if stored.iter().flatten().any(|&value| {
        value != 0
            && !(lowest_value <= value as i64 && (value as i64) <= highest_value)
    }) {
        return None;
    }
    Some(stored)
}

/// Every club's staff lists: the (club, person) pairs with their list numbers, and the counts.
///
/// A person two lists of one club both name keeps both list numbers. Values that turn out to
/// be player pindexes are dropped and counted. The pairs come back in club record (file)
/// order, because a merge of two listings of one person at one club keeps the later one: the
/// reference's insert order is this one.
fn read_staff_lists(
    game_db: &[u8],
    club_index: &ClubIndex,
    pindexes: &HashSet<u32>,
    layout: &StaffLayout,
) -> (Vec<((u32, u32), Vec<u32>)>, ListCounts) {
    let section_end = game_db.len() as i64;
    let mut counts = ListCounts::default();
    let mut listed_pairs: Vec<((u32, u32), Vec<u32>)> = Vec::new();
    for span in &club_index.record_spans {
        let Some(team_list_end) = span.team_list_end else {
            continue;
        };
        counts.clubs_checked += 1;
        let record_end = span.record_end.min(section_end);
        let Some(stored_lists) = parse_staff_lists(game_db, team_list_end, record_end, layout)
        else {
            continue;
        };
        counts.clubs_lists_fit += 1;
        let mut list_numbers_here: HashMap<u32, Vec<u32>> = HashMap::new();
        for (list_number, stored_list) in stored_lists.iter().enumerate() {
            counts.list_values += stored_list.len() as u64;
            let mut person_ids: Vec<u32> = Vec::new();
            for &value in stored_list {
                if value == 0 {
                    counts.unset_list_values += 1;
                    continue;
                }
                let person_id = value - ID_OFFSET;
                if pindexes.contains(&person_id) {
                    counts.player_values_in_lists += 1;
                    continue;
                }
                person_ids.push(person_id);
                list_numbers_here
                    .entry(person_id)
                    .or_default()
                    .push(list_number as u32);
            }
        }
        for (person_id, list_numbers) in list_numbers_here {
            listed_pairs.push(((span.club_uid, person_id), list_numbers));
        }
    }
    (listed_pairs, counts)
}

/// One row before its record is built: its contract record, the list numbers holding the
/// person, and the club whose own list holds him.
struct RowSource {
    record: Option<(i64, ChainRecord)>,
    list_numbers: Vec<u32>,
    listed_club_uid: Option<u32>,
}

/// What merging the listed and the contracted people counted.
#[derive(Debug, Default, Clone, Copy)]
struct MembershipCounts {
    listed_pairs_contracted_here: u64,
    merged_affiliate_pairs: u64,
    unresolved_contract_teams: u64,
    repeat_contracts: u64,
}

/// The record of a person at one club that is the one in effect: the latest to start.
///
/// Every own record measured has started and has not ended, so the latest start is the one he
/// is really on; a tie goes to the one stored first, which the descending offset key keeps.
fn latest_started(records: &[(i64, ChainRecord)]) -> (i64, ChainRecord) {
    let undated = Date {
        year: 1,
        month: 1,
        day: 1,
    };
    let mut best: Option<(i64, ChainRecord, (Date, i64))> = None;
    for (tag_offset, record) in records {
        let start = record.start.unwrap_or(undated);
        let key = (start, -*tag_offset);
        if best.as_ref().is_none_or(|(_, _, best_key)| key > *best_key) {
            best = Some((*tag_offset, record.clone(), key));
        }
    }
    let (tag_offset, record, _) = best.expect("a person with no record has no row");
    (tag_offset, record)
}

/// The (club, person) rows to build, each with its contract record and its list numbers.
///
/// A person a club both lists and pays is one row. A person an affiliate side lists whose
/// contract is at that side's parent belongs to the parent, keeping the side that listed him
/// and its list numbers; any other listing stands on its own at the club that made it. A
/// person nobody lists is a row wherever his contract is, and a person holding a role with no
/// contract is a row at that role's club unless a row for him there exists already.
///
/// One case the saves measured hold none of: a person listed by **both** an affiliate side and
/// its parent would be one row either way, and the two listings would write the same key, so
/// whichever club's record comes last keeps its own list numbers and the other's are lost.
fn merge_membership(
    listed_pairs: &[((u32, u32), Vec<u32>)],
    records_by_person: &HashMap<u32, Vec<(i64, ChainRecord)>>,
    header_by_person: &HashMap<u32, i64>,
    club_index: &ClubIndex,
    no_contract_roles: &HashMap<(u32, u32), NoContractRole>,
) -> (HashMap<(u32, u32), RowSource>, MembershipCounts) {
    let mut counts = MembershipCounts::default();
    let mut contracted: HashMap<(u32, u32), (i64, ChainRecord)> = HashMap::new();
    let mut clubs_by_person: HashMap<u32, HashSet<u32>> = HashMap::new();
    for (person_id, own_records) in records_by_person {
        if !header_by_person.contains_key(person_id) {
            continue;
        }
        let mut records_by_club: HashMap<u32, Vec<(i64, ChainRecord)>> = HashMap::new();
        for entry in own_records {
            let Some(club_uid) = entry.1.club_uid else {
                counts.unresolved_contract_teams += 1;
                continue;
            };
            records_by_club.entry(club_uid).or_default().push(entry.clone());
        }
        for (club_uid, club_records) in records_by_club {
            if club_records.len() > 1 {
                counts.repeat_contracts += 1;
            }
            contracted.insert((club_uid, *person_id), latest_started(&club_records));
            clubs_by_person
                .entry(*person_id)
                .or_default()
                .insert(club_uid);
        }
    }
    let parent_by_club_uid: HashMap<u32, u32> = club_index
        .clubs
        .iter()
        .filter_map(|club| club.parent_club_uid.map(|parent| (club.uid, parent)))
        .collect();
    let mut rows: HashMap<(u32, u32), RowSource> = HashMap::new();
    for (key, list_numbers) in listed_pairs {
        let (club_uid, person_id) = *key;
        if !header_by_person.contains_key(&person_id) {
            continue;
        }
        if let Some(own_record) = contracted.get(&(club_uid, person_id)) {
            counts.listed_pairs_contracted_here += 1;
            rows.insert(
                (club_uid, person_id),
                RowSource {
                    record: Some(own_record.clone()),
                    list_numbers: list_numbers.clone(),
                    listed_club_uid: Some(club_uid),
                },
            );
            continue;
        }
        let parent_club_uid = parent_by_club_uid.get(&club_uid).copied();
        let contract_clubs = clubs_by_person.get(&person_id);
        if let Some(parent_club_uid) = parent_club_uid
            && contract_clubs.is_some_and(|clubs| clubs.contains(&parent_club_uid))
        {
            counts.listed_pairs_contracted_here += 1;
            counts.merged_affiliate_pairs += 1;
            rows.insert(
                (parent_club_uid, person_id),
                RowSource {
                    record: contracted.get(&(parent_club_uid, person_id)).cloned(),
                    list_numbers: list_numbers.clone(),
                    listed_club_uid: Some(club_uid),
                },
            );
            continue;
        }
        if let Some(parent_club_uid) = parent_club_uid
            && no_contract_roles.contains_key(&(parent_club_uid, person_id))
            && !no_contract_roles.contains_key(&(club_uid, person_id))
        {
            counts.merged_affiliate_pairs += 1;
            rows.insert(
                (parent_club_uid, person_id),
                RowSource {
                    record: None,
                    list_numbers: list_numbers.clone(),
                    listed_club_uid: Some(club_uid),
                },
            );
            continue;
        }
        rows.insert(
            (club_uid, person_id),
            RowSource {
                record: None,
                list_numbers: list_numbers.clone(),
                listed_club_uid: Some(club_uid),
            },
        );
    }
    for (key, own_record) in &contracted {
        if !rows.contains_key(key) {
            rows.insert(
                *key,
                RowSource {
                    record: Some(own_record.clone()),
                    list_numbers: Vec::new(),
                    listed_club_uid: None,
                },
            );
        }
    }
    for key in no_contract_roles.keys() {
        if !rows.contains_key(key) && header_by_person.contains_key(&key.1) {
            rows.insert(
                *key,
                RowSource {
                    record: None,
                    list_numbers: Vec::new(),
                    listed_club_uid: None,
                },
            );
        }
    }
    (rows, counts)
}

/// One person's object, decoded once however many clubs give him a row.
struct PersonObject {
    header: i64,
    uid: u32,
    unique_id: Option<u32>,
    is_human_manager: bool,
    person: Option<PersonBlock>,
    block: Option<AbilityBlock>,
}

/// The unique header closing a person object, as (offset, database Unique ID).
fn closing_header(
    game_db: &[u8],
    person_id: u32,
    header: i64,
    uid: u32,
    next_header: Option<i64>,
    layout: &StaffLayout,
) -> Option<(usize, u32)> {
    let search_start = header + layout.kind_offset + 1;
    if search_start < 0 {
        return None;
    }
    let (search_end, uid_ceiling) = match next_header {
        None => (game_db.len() as i64, None),
        Some(next_header) => (
            next_header + 4,
            header_values(game_db, next_header, layout, true).map(|values| values.uid),
        ),
    };
    closing_person_header(
        game_db,
        person_id,
        search_start as usize,
        search_end as usize,
        uid,
        uid_ceiling,
    )
}

/// The nearest known header after `header`, or None when it is the last one known.
fn next_header_after(boundaries: &[i64], header: i64) -> Option<i64> {
    let position = boundaries.partition_point(|&at| at <= header);
    boundaries.get(position).copied()
}

/// [start, end) to look for one person's name block in.
///
/// A contracted person's block follows his own contract record, at most 1,534 bytes past the
/// tag on the saves measured, so the search starts just past the record. A person with no
/// record has his block in front of whatever follows his header instead. Either way the window
/// stops at the next header, so one person's block is never read as another's.
fn person_block_window(
    game_db: &[u8],
    header: i64,
    tag_offset: Option<i64>,
    next_header: Option<i64>,
    layout: &StaffLayout,
) -> (usize, usize) {
    let section_end = game_db.len() as i64;
    let (start, end) = match tag_offset {
        None => (
            header + layout.kind_offset,
            header + layout.list_only_block_search_bytes,
        ),
        Some(tag_offset) => (
            tag_offset + layout.person_block_offset_after_tag,
            tag_offset + layout.person_block_search_bytes,
        ),
    };
    let mut end = end;
    if let Some(next_header) = next_header {
        end = end.min(next_header);
    }
    end = end.min(section_end);
    let start = start.max(0);
    (start as usize, end.max(start) as usize)
}

/// The human manager's own contract records, from inside his own object.
///
/// His object runs to megabytes and his one record sits a few hundred bytes before its end,
/// so his selector is looked for over the whole object rather than in any of the layout's
/// windows. A record whose tag is where an offer's marker would be is an offer, not a job.
fn human_records(
    game_db: &[u8],
    header: i64,
    object_end: i64,
    selector: u32,
    decoder: &ContractDecoder,
    layouts: &StaffLayouts,
) -> Result<Vec<(i64, ChainRecord)>> {
    let tag = layouts.contracts.tag;
    let selector_offset = layouts.contracts.selector_offset;
    let offer_marker_offset = layouts.staff.offer_marker_offset;
    let needle = selector.to_le_bytes();
    let mut records = Vec::new();
    let mut hit = find_bytes(game_db, &needle, header, object_end);
    while let Some(at) = hit {
        let tag_offset = at - selector_offset;
        if tag_offset >= header
            && starts_with(game_db, tag, tag_offset)
            && !offer_marker_offset.is_some_and(|offset| starts_with(game_db, tag, at + offset))
        {
            let record = decoder.decode_chain_record(game_db, tag_offset)?;
            if record.has_terms() {
                records.push((tag_offset, record));
            }
        }
        hit = find_bytes(game_db, &needle, at + 1, object_end);
    }
    Ok(records)
}

/// The slot a team holds in the list of the club that fields it, or None.
fn team_slot(club_index: &ClubIndex, team_id: Option<u32>) -> Option<u32> {
    let team_id = team_id?;
    club_index
        .team_to_club
        .get(&team_id)
        .or_else(|| club_index.affiliate_team_to_club.get(&team_id))
        .map(|&(_club_uid, slot)| slot)
}

/// One member of staff at one club.
pub struct Staff {
    pub uid: u32,
    pub unique_id: Option<u32>,
    pub is_human_manager: bool,
    pub name: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub common_name: Option<String>,
    pub full_name: Option<String>,
    pub legal_name: Option<String>,
    pub birth_date: Option<Date>,
    pub age: Option<u32>,
    pub nation_id: Option<u32>,
    pub club_uid: u32,
    pub club_name: String,
    pub team_id: Option<u32>,
    pub team_slot: Option<u32>,
    /// The job code from the person's record; None where the layout reads none, which is
    /// every row on FM26.
    pub job_code: Option<u8>,
    pub listed_club_uid: Option<u32>,
    pub listed_club_name: Option<String>,
    pub in_club_lists: bool,
    pub list_indexes: Vec<u32>,
    pub has_contract: bool,
    pub wage: Option<u32>,
    pub contract_start: Option<Date>,
    pub contract_end: Option<Date>,
    pub ability: Option<Ability>,
    pub personality: Option<Personality>,
    /// `adaptability` then the layout's ratings, in the model's field order; None without a
    /// name block, since adaptability comes from the personality it carries.
    pub attributes: Option<Vec<(&'static str, Option<u32>)>>,
    pub preferences: Option<Vec<(&'static str, u32)>>,
    /// The 27 `unknown` keys of [`UNKNOWN_KEYS`], in that order, None where not read.
    pub unknown: Vec<Option<u32>>,
}

/// The label `fmsave`'s `StaffJob` gives a stored code: its member name, lowercased.
fn job_label(code: u8) -> &'static str {
    match code {
        2 => "coach",
        4 => "chairperson",
        6 => "director",
        8 => "managing_director",
        10 => "director_of_football",
        12 => "physio",
        14 => "scout",
        16 => "manager",
        20 => "assistant_manager",
        34 => "goalkeeping_coach",
        38 => "chief_doctor",
        40 => "head_of_sports_science",
        48 => "sports_scientist",
        50 => "head_physio",
        60 => "performance_analyst",
        64 => "head_of_youth_development",
        88 => "technical_director",
        _ => "unknown",
    }
}

impl Staff {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Staff`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(1024);
        out.push('{');
        push_u32_field(&mut out, "uid", self.uid);
        push_option_u32_field(&mut out, "unique_id", self.unique_id);
        push_bool_field(&mut out, "is_human_manager", self.is_human_manager);
        push_option_string_field(&mut out, "name", &self.name);
        push_option_string_field(&mut out, "first_name", &self.first_name);
        push_option_string_field(&mut out, "last_name", &self.last_name);
        push_option_string_field(&mut out, "common_name", &self.common_name);
        push_option_string_field(&mut out, "full_name", &self.full_name);
        push_option_string_field(&mut out, "legal_name", &self.legal_name);
        push_option_date_field(&mut out, "birth_date", self.birth_date);
        push_option_u32_field(&mut out, "age", self.age);
        push_option_u32_field(&mut out, "nation_id", self.nation_id);
        push_u32_field(&mut out, "club_uid", self.club_uid);
        push_string_field(&mut out, "club_name", &self.club_name);
        push_option_u32_field(&mut out, "team_id", self.team_id);
        push_option_u32_field(&mut out, "team_slot", self.team_slot);
        // A coded value exports as its label and the raw code beside it, both or neither.
        out.push_str("\"job\":");
        match self.job_code {
            Some(code) => push_json_string(&mut out, job_label(code)),
            None => out.push_str("null"),
        }
        out.push(',');
        push_option_u32_field(&mut out, "job_code", self.job_code.map(u32::from));
        push_option_u32_field(&mut out, "listed_club_uid", self.listed_club_uid);
        push_option_string_field(&mut out, "listed_club_name", &self.listed_club_name);
        push_bool_field(&mut out, "in_club_lists", self.in_club_lists);
        out.push_str("\"list_indexes\":[");
        for (index, list_number) in self.list_indexes.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(&list_number.to_string());
        }
        out.push_str("],");
        push_bool_field(&mut out, "has_contract", self.has_contract);
        push_option_u32_field(&mut out, "wage", self.wage);
        push_option_date_field(&mut out, "contract_start", self.contract_start);
        push_option_date_field(&mut out, "contract_end", self.contract_end);
        out.push_str("\"ability\":{");
        match self.ability {
            Some(ability) => {
                push_u32_field(&mut out, "current", ability.current);
                push_option_u32_field(&mut out, "potential", ability.potential);
                push_option_i32_field(
                    &mut out,
                    "potential_range_code",
                    ability.potential_range_code,
                );
            }
            None => {
                push_option_u32_field(&mut out, "current", None);
                push_option_u32_field(&mut out, "potential", None);
                push_option_i32_field(&mut out, "potential_range_code", None);
            }
        }
        trim_trailing_comma(&mut out);
        out.push_str("},");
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
        for (index, name) in PERSONALITY_NAMES.into_iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(name);
            out.push_str("\":");
            match &self.personality {
                Some(personality) => {
                    out.push_str(&(personality.values[index] as u32).to_string())
                }
                None => out.push_str("null"),
            }
        }
        out.push_str("},");
        out.push_str("\"attributes\":{");
        for (index, name) in ["adaptability"]
            .into_iter()
            .chain(ATTRIBUTE_NAMES)
            .enumerate()
        {
            if index > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(name);
            out.push_str("\":");
            let value = self
                .attributes
                .as_ref()
                .and_then(|attributes| {
                    attributes
                        .iter()
                        .find(|(attribute_name, _)| *attribute_name == name)
                        .and_then(|(_, value)| *value)
                })
                .map(u32::from);
            match value {
                Some(value) => out.push_str(&value.to_string()),
                None => out.push_str("null"),
            }
        }
        out.push_str("},");
        out.push_str("\"preferences\":{");
        match &self.preferences {
            Some(preferences) => {
                for (index, (name, value)) in preferences.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push('"');
                    out.push_str(name);
                    out.push_str("\":");
                    out.push_str(&value.to_string());
                }
            }
            // A missing group keeps every key, all null, the way the reference exports it.
            None => {
                for (index, name) in PREFERENCE_NAMES.into_iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push('"');
                    out.push_str(name);
                    out.push_str("\":null");
                }
            }
        }
        trim_trailing_comma(&mut out);
        out.push_str("},");
        out.push_str("\"unknown\":{");
        for (index, name) in UNKNOWN_KEYS.into_iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(name);
            out.push_str("\":");
            match self.unknown.get(index).copied().flatten() {
                Some(value) => out.push_str(&value.to_string()),
                None => out.push_str("null"),
            }
        }
        out.push_str("}}");
        out
    }
}

/// The named preferences, in the order `StaffPreferences` declares them; a row whose ability
/// block did not read still exports every one of them, all null.
const PREFERENCE_NAMES: [&str; 14] = [
    "attacking",
    "business",
    "directness",
    "interference",
    "patience",
    "trigger_press",
    "resources",
    "buying_players",
    "mind_games",
    "flexibility",
    "hardness_of_training",
    "squad_rotation",
    "tempo",
    "width",
];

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

fn push_bool_field(out: &mut String, name: &str, value: bool) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    out.push_str(if value { "true" } else { "false" });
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

/// What the staff read counted, mirroring the reference's `StaffStats` so a disagreement in
/// the row set can be traced to the stage that produced it.
#[derive(Debug, Default, Clone, Copy)]
pub struct StaffCounts {
    pub clubs_checked: u64,
    pub clubs_lists_fit: u64,
    pub list_values: u64,
    pub player_values_in_lists: u64,
    pub unset_list_values: u64,
    pub listed_persons: u64,
    pub listed_persons_staff: u64,
    pub staff_objects: u64,
    pub ability_signatures: u64,
    pub preference_slots_in_range: u64,
    pub codes_in_set: u64,
    pub block_40_in_range: u64,
    pub persons: u64,
    pub persons_with_block: u64,
    pub discovery_hits: u64,
    pub untailed_hits: u64,
    pub club_record_hits: u64,
    pub unowned_tailed_hits: u64,
    pub owned_records: u64,
    pub non_staff_tailed_hits: u64,
    pub offer_records: u64,
    pub listed_pairs: u64,
    pub listed_pairs_contracted_here: u64,
    pub merged_affiliate_pairs: u64,
    pub ambiguous_headers: u64,
    pub unlocated_persons: u64,
    pub unresolved_contract_teams: u64,
    pub repeat_contracts: u64,
    pub human_found: bool,
    pub no_contract_roles: u64,
}

/// The staff table of one save.
pub struct StaffTable {
    pub staff: Vec<Staff>,
    pub counts: StaffCounts,
    pub section_ms: f64,
    pub clubs_ms: f64,
    pub players_ms: f64,
    pub lists_ms: f64,
    pub discovery_ms: f64,
    pub roles_ms: f64,
    pub objects_ms: f64,
    pub rows_ms: f64,
}

impl StaffTable {
    /// Every row's JSON line, in the order the people's objects sit in the section.
    pub fn json_lines(&self) -> Vec<String> {
        self.staff.iter().map(Staff::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        let counts = &self.counts;
        format!(
            "{} staff ({} persons, {} with a name block, human manager {}) in {:.1} ms: \
             section {:.1} ms, club index {:.1} ms, player records {:.1} ms, lists {:.1} ms \
             ({} values, {} of them players), contracts {:.1} ms ({} hits: {} untailed, {} in \
             club records, {} unowned, {} offers, {} owned records), roles {:.1} ms ({} roles), \
             objects {:.1} ms ({} staff objects, {} ability blocks), rows {:.1} ms; \
             {} listed pairs ({} paid here, {} merged from an affiliate side, {} of the \
             people listed have a staff object); \
             {} contract teams unresolved, {} repeated contracts, {} preference slots in range, \
             {} code sets, {} block-40 runs of {}",
            self.staff.len(),
            counts.persons,
            counts.persons_with_block,
            if counts.human_found { "found" } else { "absent" },
            self.rows_ms
                + self.objects_ms
                + self.roles_ms
                + self.discovery_ms
                + self.lists_ms
                + self.players_ms
                + self.clubs_ms
                + self.section_ms,
            self.section_ms,
            self.clubs_ms,
            self.players_ms,
            self.lists_ms,
            counts.list_values,
            counts.player_values_in_lists,
            self.discovery_ms,
            counts.discovery_hits,
            counts.untailed_hits,
            counts.club_record_hits,
            counts.unowned_tailed_hits,
            counts.offer_records,
            counts.owned_records,
            self.roles_ms,
            counts.no_contract_roles,
            self.objects_ms,
            counts.staff_objects,
            counts.ability_signatures,
            self.rows_ms,
            counts.listed_pairs,
            counts.listed_pairs_contracted_here,
            counts.merged_affiliate_pairs,
            counts.listed_persons_staff,
            counts.unresolved_contract_teams,
            counts.repeat_contracts,
            counts.preference_slots_in_range,
            counts.codes_in_set,
            counts.block_40_in_range,
            counts.staff_objects,
        )
    }
}

/// Read the staff table of one save.
///
/// One `game_db` decompression serves the name pools, the player records, the club index and
/// every pass here, and the `humans` section is read beside it for the human manager's id.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<StaffTable> {
    let layouts = staff_layouts_for(info)?;
    let major = info
        .game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok());
    let Some((player_records_layout, _, pool_layout)) = major.and_then(player_layouts) else {
        return Err(Error::Corrupt(format!(
            "{} is a game this reader carries no player layouts for",
            info.game
        )));
    };
    let Some(clock) = info.game_date else {
        return Err(Error::Corrupt(
            "the save's in-game date is unreadable, so staff ages and contract dates cannot be \
             decoded"
                .into(),
        ));
    };
    let club_layouts = clubs::club_layouts_for(info)?;
    let started = Instant::now();
    let game_db = container.section("game_db")?;
    let humans = container.section("humans")?;
    let section_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let club_read = clubs::read_index(&game_db, &club_layouts)?;
    let club_index = &club_read.index;
    let clubs_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let pools = locate_name_pools(&game_db, pool_layout)?;
    let player_records =
        locate_player_records(&game_db, pools.end_offset, player_records_layout)?;
    let pindexes: HashSet<u32> = player_records.pindexes.iter().copied().collect();
    let players_ms = started.elapsed().as_secs_f64() * 1000.0;

    let decoder = PlayerDecoder::new(
        player_records_layout,
        layouts.person_blocks,
        &pools,
        clock,
        club_index,
    );
    let contract_decoder = ContractDecoder::new(layouts.contracts, club_index);
    let human_selector = first_human_selector(&humans, layouts.humans)?;
    let mut counts = StaffCounts::default();

    let started = Instant::now();
    let (listed_pairs, list_counts) =
        read_staff_lists(&game_db, club_index, &pindexes, layouts.staff);
    let lists_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let discovery = discover_contracts(
        &game_db,
        &pindexes,
        human_selector,
        &contract_decoder,
        &layouts,
        club_index,
    )?;
    let discovery_ms = started.elapsed().as_secs_f64() * 1000.0;

    let started = Instant::now();
    let no_contract = discover_no_contract_roles(
        &game_db,
        &pindexes,
        human_selector,
        &contract_decoder,
        &layouts,
        club_index,
    )?;
    let roles_ms = started.elapsed().as_secs_f64() * 1000.0;

    counts.clubs_checked = list_counts.clubs_checked;
    counts.clubs_lists_fit = list_counts.clubs_lists_fit;
    counts.list_values = list_counts.list_values;
    counts.player_values_in_lists = list_counts.player_values_in_lists;
    counts.unset_list_values = list_counts.unset_list_values;
    counts.listed_pairs = listed_pairs.len() as u64;
    counts.discovery_hits = discovery.hits;
    counts.untailed_hits = discovery.untailed_hits;
    counts.club_record_hits = discovery.club_record_hits;
    counts.unowned_tailed_hits = discovery.unowned_tailed_hits;
    counts.owned_records = discovery.owned_records;
    counts.non_staff_tailed_hits = discovery.non_staff_tailed_hits;
    counts.offer_records = discovery.offer_records;
    counts.no_contract_roles = no_contract.roles.len() as u64;

    // Every header the decode knows of, so a name-block window can stop at the next one.
    let mut header_by_person = discovery.header_by_person.clone();
    for (&person_id, &header) in &no_contract.header_by_person {
        header_by_person.entry(person_id).or_insert(header);
    }
    let mut listed_persons: Vec<u32> = listed_pairs
        .iter()
        .map(|((_, person_id), _)| *person_id)
        .collect();
    listed_persons.sort_unstable();
    listed_persons.dedup();
    counts.listed_persons = listed_persons.len() as u64;
    let pindex_offset = player_records_layout.pindex_offset;
    for &person_id in &listed_persons {
        if header_by_person.contains_key(&person_id) {
            continue;
        }
        match locate_listed_header(
            &game_db,
            person_id,
            &player_records,
            layouts.staff,
            pindex_offset,
        ) {
            Ok(Some(header)) => {
                header_by_person.insert(person_id, header);
            }
            Ok(None) => counts.unlocated_persons += 1,
            Err(_) => counts.ambiguous_headers += 1,
        }
    }

    let mut records_by_person = discovery.records_by_person;
    let mut human_person_id: Option<u32> = None;
    if let Some(selector) = human_selector
        && let Some(human_header) = locate_human_header(&game_db, selector, layouts.staff)
    {
        human_person_id = Some(selector - ID_OFFSET);
        header_by_person.insert(selector - ID_OFFSET, human_header);
    }

    let mut boundaries: Vec<i64> = player_records
        .record_offsets
        .iter()
        .map(|&offset| offset as i64 + pindex_offset)
        .collect();
    boundaries.extend(header_by_person.values().copied());
    boundaries.sort_unstable();
    boundaries.dedup();

    if let Some(person_id) = human_person_id {
        let human_header = header_by_person[&person_id];
        let next_header = next_header_after(&boundaries, human_header);
        let mut object_end = next_header.unwrap_or(game_db.len() as i64);
        // The same closing header ends his name-block window below, so his records and his
        // block are looked for inside one object.
        if layouts.person_blocks.require_unique_candidate
            || layouts.staff.human_personality_floor.is_some()
        {
            let human_uid = header_values(&game_db, human_header, layouts.staff, true)
                .map(|values| values.uid)
                .unwrap_or(0);
            if let Some((closing, _uid)) = closing_header(
                &game_db,
                person_id,
                human_header,
                human_uid,
                next_header,
                layouts.staff,
            ) {
                object_end = object_end.min(closing as i64);
            }
        }
        let found_records = human_records(
            &game_db,
            human_header,
            object_end,
            human_selector.expect("a human id implies a selector"),
            &contract_decoder,
            &layouts,
        )?;
        if found_records.is_empty() {
            header_by_person.remove(&person_id);
            human_person_id = None;
        } else {
            records_by_person.insert(person_id, found_records);
        }
    }

    let (mut rows_by_club_and_person, membership) = merge_membership(
        &listed_pairs,
        &records_by_person,
        &header_by_person,
        club_index,
        &no_contract.roles,
    );
    counts.listed_pairs_contracted_here = membership.listed_pairs_contracted_here;
    counts.merged_affiliate_pairs = membership.merged_affiliate_pairs;
    counts.unresolved_contract_teams = membership.unresolved_contract_teams;
    counts.repeat_contracts = membership.repeat_contracts;
    if let Some(person_id) = human_person_id {
        let human_record = latest_started(
            records_by_person
                .get(&person_id)
                .expect("a human row implies his records"),
        );
        match human_record.1.club_uid {
            None => {
                header_by_person.remove(&person_id);
                human_person_id = None;
            }
            Some(human_club_uid) => {
                rows_by_club_and_person.insert(
                    (human_club_uid, person_id),
                    RowSource {
                        record: Some(human_record),
                        list_numbers: Vec::new(),
                        listed_club_uid: None,
                    },
                );
            }
        }
    }
    counts.human_found = human_person_id.is_some();

    let objects_started = Instant::now();
    let mut row_persons: Vec<u32> = rows_by_club_and_person
        .keys()
        .map(|&(_, person)| person)
        .collect();
    row_persons.sort_unstable();
    row_persons.dedup();
    counts.persons = row_persons.len() as u64;
    let mut objects: HashMap<u32, PersonObject> = HashMap::with_capacity(row_persons.len());
    for person_id in row_persons {
        let header = header_by_person[&person_id];
        let values = header_values(&game_db, header, layouts.staff, true)
            .expect("every header here passed the same test when it was located");
        let is_human_manager = values.kind as i64 == layouts.staff.human_kind;
        let mut block: Option<AbilityBlock> = None;
        if !is_human_manager {
            counts.staff_objects += 1;
            let (read_block, slots_ok, codes_ok, further_ok) =
                read_ability_block(&game_db, header, layouts.staff);
            if read_block.is_some() {
                counts.ability_signatures += 1;
            }
            counts.preference_slots_in_range += u64::from(slots_ok);
            counts.codes_in_set += u64::from(codes_ok);
            counts.block_40_in_range += u64::from(further_ok);
            block = read_block;
        }
        let next_header = next_header_after(&boundaries, header);
        let closing = closing_header(
            &game_db,
            person_id,
            header,
            values.uid,
            next_header,
            layouts.staff,
        );
        let unique_id = closing.map(|(_, unique_id)| unique_id);
        let human_floor = layouts.staff.human_personality_floor;
        let mut person_boundary = next_header;
        // Where the human's own block can store a personality byte the ordinary search skips,
        // his window ends at his closing header, so the block of whoever follows is never his.
        if let Some((closing_at, _)) = closing
            && (layouts.person_blocks.require_unique_candidate
                || (is_human_manager && human_floor.is_some()))
        {
            person_boundary = Some(closing_at as i64);
        }
        let tag_offset = records_by_person
            .get(&person_id)
            .map(|own_records| latest_started(own_records).0);
        let (window_start, window_end) = person_block_window(
            &game_db,
            header,
            tag_offset,
            person_boundary,
            layouts.staff,
        );
        let mut person = decoder.decode_person(&game_db, window_start, window_end)?;
        if person.is_none()
            && is_human_manager
            && let Some(floor) = human_floor
        {
            person = decoder.decode_person_with_floor(
                &game_db,
                window_start,
                window_end,
                floor as u8,
            )?;
        }
        if person.is_some() {
            counts.persons_with_block += 1;
        }
        objects.insert(
            person_id,
            PersonObject {
                header,
                uid: values.uid,
                unique_id,
                is_human_manager,
                person,
                block,
            },
        );
    }
    let objects_ms = objects_started.elapsed().as_secs_f64() * 1000.0;
    counts.listed_persons_staff = listed_persons
        .iter()
        .filter(|&&person_id| {
            objects.get(&person_id).is_some_and(|object| {
                !object.is_human_manager && object.person.is_some()
            })
        })
        .count() as u64;

    let rows_started = Instant::now();
    let mut keys: Vec<(u32, u32)> = rows_by_club_and_person.keys().copied().collect();
    keys.sort_by_key(|&(club_uid, person_id)| (objects[&person_id].header, club_uid));
    let mut staff = Vec::with_capacity(keys.len());
    for key in keys {
        let (club_uid, person_id) = key;
        let source = &rows_by_club_and_person[&key];
        let person_object = &objects[&person_id];
        let record = source.record.as_ref().map(|(_, record)| record);
        let role = no_contract.roles.get(&key);
        // A row's team and job come from its contract record, else from a role it holds with
        // no contract, else from neither.
        let (team_id, job) = match &source.record {
            Some((tag_offset, record)) => (
                Some(record.team_id),
                job_code(
                    &game_db,
                    tag_offset + layouts.contracts.selector_offset,
                    layouts.staff,
                ),
            ),
            None => match role {
                Some(role) => (Some(role.team_id), role.job_code),
                None => (None, None),
            },
        };
        let club = club_index.club(club_uid);
        let listed_club = source
            .listed_club_uid
            .and_then(|listed_club_uid| club_index.club(listed_club_uid));
        let personality = person_object.person.as_ref().map(|person| person.personality);
        staff.push(Staff {
            uid: person_object.uid,
            unique_id: person_object.unique_id,
            is_human_manager: person_object.is_human_manager,
            name: person_object.person.as_ref().and_then(|p| p.name.clone()),
            first_name: person_object
                .person
                .as_ref()
                .and_then(|p| p.first_name.clone()),
            last_name: person_object
                .person
                .as_ref()
                .and_then(|p| p.last_name.clone()),
            common_name: person_object
                .person
                .as_ref()
                .and_then(|p| p.common_name.clone()),
            full_name: person_object
                .person
                .as_ref()
                .and_then(|p| p.full_name.clone()),
            legal_name: person_object
                .person
                .as_ref()
                .and_then(|p| p.legal_name.clone()),
            birth_date: person_object.person.as_ref().and_then(|p| p.birth_date),
            age: person_object.person.as_ref().and_then(|p| p.age),
            nation_id: person_object
                .person
                .as_ref()
                .and_then(|p| p.nation_id),
            club_uid,
            club_name: club.map(|club| club.name.clone()).unwrap_or_default(),
            team_id,
            team_slot: team_slot(club_index, team_id),
            job_code: job,
            listed_club_uid: source.listed_club_uid,
            listed_club_name: listed_club.map(|club| club.name.clone()),
            in_club_lists: !source.list_numbers.is_empty(),
            list_indexes: source.list_numbers.clone(),
            has_contract: record.is_some(),
            wage: record.map(|record| record.wage),
            contract_start: record.and_then(|record| record.start),
            contract_end: record.and_then(|record| record.end),
            ability: person_object.block.as_ref().map(|block| Ability {
                current: block.current,
                potential: Some(block.potential),
                potential_range_code: None,
            }),
            personality,
            attributes: staff_attributes(
                person_object.person.as_ref(),
                person_object.block.as_ref(),
                layouts.staff,
            ),
            preferences: person_object
                .block
                .as_ref()
                .map(|block| named_preferences(block, layouts.staff)),
            unknown: unknown_values(
                person_object.block.as_ref(),
                record,
                layouts.staff,
            ),
        });
    }
    let rows_ms = rows_started.elapsed().as_secs_f64() * 1000.0;

    Ok(StaffTable {
        staff,
        counts,
        section_ms,
        clubs_ms,
        players_ms,
        lists_ms,
        discovery_ms,
        roles_ms,
        objects_ms,
        rows_ms,
    })
}

/// `adaptability` and the layout's ratings, in `StaffAttributes`' field order.
///
/// None without a name block: adaptability comes from the personality that block carries, so
/// the whole group is missing with it, exactly as the reference exports it.
fn staff_attributes(
    person: Option<&PersonBlock>,
    block: Option<&AbilityBlock>,
    layout: &StaffLayout,
) -> Option<Vec<(&'static str, Option<u32>)>> {
    let personality = person.map(|person| person.personality)?;
    let mut ratings: Vec<(&'static str, Option<u32>)> = Vec::new();
    if let Some(block) = block {
        let (lowest, highest) = layout.block_40_range;
        for &(name, slot) in layout.rated_block_slots {
            let value = block.further[slot as usize] as i64;
            ratings.push((name, (lowest <= value && value <= highest).then_some(value as u32)));
        }
        for &(name, slot, maximum) in layout.rated_preference_slots {
            let value = block.preferences[slot as usize] as i64;
            ratings.push((name, (1 <= value && value <= maximum).then_some(value as u32)));
        }
    }
    let mut attributes = Vec::with_capacity(ATTRIBUTE_NAMES.len() + 1);
    attributes.push(("adaptability", Some(personality.values[0] as u32)));
    for name in ATTRIBUTE_NAMES {
        let value = ratings
            .iter()
            .find(|(rated_name, _)| *rated_name == name)
            .and_then(|(_, value)| *value);
        attributes.push((name, value));
    }
    Some(attributes)
}

/// One row's `unknown` values, in [`UNKNOWN_KEYS`] order.
///
/// The object's keys come first and the contract's after them; a source that did not read
/// stays absent, so a person whose ability block does not read carries none of its keys and a
/// person with no contract none of the contract's.
fn unknown_values(
    block: Option<&AbilityBlock>,
    record: Option<&ChainRecord>,
    layout: &StaffLayout,
) -> Vec<Option<u32>> {
    let mut values = vec![None; UNKNOWN_KEYS.len()];
    if let Some(block) = block {
        values[0] = Some(block.entry_count as u32);
        values[1] = Some(block.r4 as u32);
        for (index, &code) in block.codes.iter().enumerate() {
            values[2 + index] = Some(code as u32);
        }
        for (index, &slot) in layout.unnamed_preference_slots.iter().enumerate() {
            values[10 + index] = Some(block.preferences[slot as usize] as u32);
        }
    }
    if let Some(tail) = record.and_then(|record| record.tail.as_ref()) {
        values[FIRST_CONTRACT_UNKNOWN_KEY] = Some(tail.squad_status as u32);
        values[FIRST_CONTRACT_UNKNOWN_KEY + 1] = Some(tail.e37 as u32);
        values[FIRST_CONTRACT_UNKNOWN_KEY + 2] = Some(tail.e38 as u32);
        values[FIRST_CONTRACT_UNKNOWN_KEY + 3] = Some(tail.e39 as u32);
    }
    if let Some(contract_type) = record.and_then(|record| record.contract_type) {
        values[FIRST_CONTRACT_UNKNOWN_KEY + 4] = Some(contract_type as u32);
    }
    values
}

#[cfg(test)]
mod tests;
