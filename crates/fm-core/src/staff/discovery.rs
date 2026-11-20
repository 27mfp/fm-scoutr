//! Locate the person headers, contracts and unpaid roles used to build the staff roster.

use std::collections::{HashMap, HashSet};

use crate::bytes::{byte_at, find_bytes, rfind_bytes, starts_with, u32_at};
use crate::clubs::{self, ClubIndex};
use crate::container::{Error, Result};
use crate::contracts::chain::{ChainRecord, ContractDecoder};
use crate::layouts::StaffLayout;
use crate::scan::PlayerRecords;

use super::{ID_OFFSET, StaffLayouts, header_values};

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("game_db: {message}"))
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
pub(super) struct Discovery {
    /// Each person's own records as (tag offset, record), in file order.
    pub(super) records_by_person: HashMap<u32, Vec<(i64, ChainRecord)>>,
    /// The header the search behind each person's first record found.
    pub(super) header_by_person: HashMap<u32, i64>,
    pub(super) hits: u64,
    pub(super) untailed_hits: u64,
    pub(super) club_record_hits: u64,
    pub(super) unowned_tailed_hits: u64,
    pub(super) owned_records: u64,
    pub(super) non_staff_tailed_hits: u64,
    pub(super) offer_records: u64,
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
fn inside_closed_club(closed_spans: &[clubs::ClubSpan], position: &mut usize, offset: i64) -> bool {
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
pub(super) fn locate_listed_header(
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
pub(super) fn locate_human_header(
    game_db: &[u8],
    selector: u32,
    layout: &StaffLayout,
) -> Option<i64> {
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
pub(super) fn discover_contracts(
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
        if staff_layout.offer_marker_offset.is_some_and(|offset| {
            starts_with(game_db, &pattern.tag, tag_offset + selector_offset + offset)
        }) {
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
pub(super) struct NoContractRole {
    pub(super) team_id: u32,
    pub(super) job_code: Option<u8>,
}

/// What the pass for roles held with no contract found.
pub(super) struct NoContractRoles {
    /// (club uid, person id) to the role's record.
    pub(super) roles: HashMap<(u32, u32), NoContractRole>,
    pub(super) header_by_person: HashMap<u32, i64>,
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
pub(super) fn job_code(game_db: &[u8], selector_at: i64, layout: &StaffLayout) -> Option<u8> {
    let job_offset = layout.job_offset?;
    byte_at(game_db, selector_at + job_offset)
}

/// Every club role a person who is not a player holds with no contract, from one pass.
///
/// The pattern is the contract tag, the layout's lead bytes, then a selector and a team id
/// bounded exactly as the contract pass bounds its own. A record belongs to a person only when
/// its team id resolves to a club and his own header sits in front of it; a person holding two
/// such roles at one club keeps the first in file order.
pub(super) fn discover_no_contract_roles(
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
