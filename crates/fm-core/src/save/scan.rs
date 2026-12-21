//! Locating the name pools and player records in `game_db`.
//!
//! Player records are found by two scans, the same way the reference decoder finds them: a
//! fast marker anchor (four fixed bytes at a fixed offset into each record), and a
//! completeness pass over the region after the name pools for the
//! ratings-then-attributes shape, which catches the rare records the marker misses. Both
//! passes feed one acceptance check, so a record is a record no matter which pass saw it.
//!
//! The completeness pass is bounded the way the reference bounds it: the 69-byte pattern
//! can only match inside a run of bytes that all lie in the hull of the rating and
//! attribute ranges, so the exact check only ever looks at those (rare) runs, never at the
//! whole post-pool region byte by byte. The name pools are located first because the
//! completeness pass starts where they end.
//!
//! `players.rs` decodes the records this module locates; it imports from here, never the
//! other way around.

use std::collections::HashSet;

use crate::container::{Error, Result};
use crate::layouts::{NamePoolLayout, PersonBlockLayout, PlayerRecordLayout};

/// The id word a record uses for "no reference".
pub const MISSING_REFERENCE: u32 = 0xFFFF_FFFF;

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

/// The low bit of every byte lane; used to find a byte value with the classic SWAR trick,
/// which keeps whole-buffer marker scans at word speed without a dependency.
const BYTE_ONES: u64 = 0x0101_0101_0101_0101;
const BYTE_HIGH_BITS: u64 = 0x8080_8080_8080_8080;

/// One set bit per byte of `word` whose value is at least `n`; exact for `n <= 128`.
///
/// Setting each lane's high bit before subtracting keeps the lanes from borrowing into each
/// other. The subtraction alone then under-reports bytes in `[128, 128 + n)`, whose stored
/// high bit the subtraction clears again; OR-ing the original word back in restores them.
fn lane_ge(word: u64, n: u64) -> u64 {
    (((word | BYTE_HIGH_BITS).wrapping_sub(n * BYTE_ONES)) | word) & BYTE_HIGH_BITS
}

/// One set bit per byte of `word` that is zero.
///
/// The well-known `(x - ones) & !x & high` only answers "is any byte zero": a borrow chain
/// from a zero byte also lights up the lanes after it, so it cannot pick out the zero lanes
/// themselves. Zero is exactly "not at least 1", via [`lane_ge`].
fn zero_byte_mask(word: u64) -> u64 {
    !lane_ge(word, 1) & BYTE_HIGH_BITS
}

/// Call `f` with every offset in `[from, end)` where `needle` starts; a false return
/// stops the scan. Overlapping occurrences are all reported, as `bytes.find` reports them.
pub(crate) fn for_each_match(
    buf: &[u8],
    needle: &[u8],
    from: usize,
    end: usize,
    f: &mut impl FnMut(usize) -> bool,
) {
    let Some((&first, rest)) = needle.split_first() else {
        return;
    };
    let fill = first as u64 * BYTE_ONES;
    let end = end.min(buf.len());
    let mut at = from.min(end);
    while at + 8 <= end {
        let word = u64::from_le_bytes(buf[at..at + 8].try_into().expect("8 bytes"));
        let mut mask = zero_byte_mask(word ^ fill);
        while mask != 0 {
            let position = at + (mask.trailing_zeros() >> 3) as usize;
            mask &= mask - 1;
            // The second byte kills most candidates; only then is the full tail compared.
            if position + needle.len() <= end
                && (rest.is_empty() || buf[position + 1] == rest[0])
                && (needle.len() <= 2 || &buf[position + 2..position + needle.len()] == &rest[1..])
            {
                if !f(position) {
                    return;
                }
            }
        }
        at += 8;
    }
    while at < end {
        if buf[at] == first
            && at + needle.len() <= end
            && (rest.is_empty() || buf[at + 1] == rest[0])
            && (needle.len() <= 2 || &buf[at + 2..at + needle.len()] == &rest[1..])
            && !f(at)
        {
            return;
        }
        at += 1;
    }
}

/// The name pools of one game edition, or None for an edition this reader carries no
/// layouts for. The layouts for FM27 are the ones registered for `27.0.0+2486695`, which
/// is what the reference borrows for unregistered FM27 builds on this machine.
pub fn player_layouts(
    major: u16,
) -> Option<(
    &'static PlayerRecordLayout,
    &'static PersonBlockLayout,
    &'static NamePoolLayout,
)> {
    match major {
        26 => Some((
            &crate::layouts::fm26::PLAYER_RECORDS,
            &crate::layouts::fm26::PERSON_BLOCKS,
            &crate::layouts::fm26::NAME_POOLS,
        )),
        27 => Some((
            &crate::layouts::fm27::PLAYER_RECORDS,
            &crate::layouts::fm27::PERSON_BLOCKS,
            &crate::layouts::fm27::NAME_POOLS,
        )),
        _ => None,
    }
}

/// Where one name pool's entries sit: `entry_offsets[i]` is the offset of entry i's byte
/// length word, with that many UTF-8 bytes after it.
#[derive(Debug, Clone)]
pub struct PoolIndex {
    entry_offsets: Vec<usize>,
    pool_name: &'static str,
}

impl PoolIndex {
    /// The table was indexed only after verifying that each ID equals its ordinal.
    pub(crate) fn ids(&self) -> std::ops::Range<u32> {
        0..self.entry_offsets.len() as u32
    }

    /// The name stored at `index`, or None for the missing id, an out-of-range index, or a
    /// blank entry.
    pub fn name_at<'a>(&self, buf: &'a [u8], index: u32) -> Result<Option<&'a str>> {
        if index == MISSING_REFERENCE {
            return Ok(None);
        }
        let Some(&length_at) = self.entry_offsets.get(index as usize) else {
            return Ok(None);
        };
        let Some(length) = u32_at(buf, length_at) else {
            return Err(Error::Corrupt(format!(
                "game_db: name {index} of the {} pool lies outside the section",
                self.pool_name
            )));
        };
        if length == 0 {
            return Ok(None);
        }
        let start = length_at + 4;
        let Some(bytes) = buf.get(start..start + length as usize) else {
            return Err(Error::Corrupt(format!(
                "game_db: name {index} of the {} pool lies outside the section",
                self.pool_name
            )));
        };
        std::str::from_utf8(bytes).map(Some).map_err(|_| {
            Error::Corrupt(format!(
                "game_db: name {index} of the {} pool is not valid UTF-8",
                self.pool_name
            ))
        })
    }
}

/// The three pools in stored order, and the first byte after the last one.
#[derive(Debug, Clone)]
pub struct NamePools {
    pub first_names: PoolIndex,
    pub surnames: PoolIndex,
    pub common_names: PoolIndex,
    /// Where the completeness scan starts: nothing before this is a player record.
    pub end_offset: usize,
}

/// Find the pools after their signature and index every entry, decoding no text.
pub fn locate_name_pools(buf: &[u8], layout: &NamePoolLayout) -> Result<NamePools> {
    pools_from_signature_hits(buf, layout, &signature_candidates(buf, layout))
}

/// The pools behind a set of signature occurrences: exactly one occurrence must lead to
/// three checked pools, and its error is what a failed location reports.
fn pools_from_signature_hits(
    buf: &[u8],
    layout: &NamePoolLayout,
    hits: &[usize],
) -> Result<NamePools> {
    let mut found: Option<NamePools> = None;
    let mut first_error: Option<Error> = None;
    for &signature_at in hits {
        match read_pools(buf, signature_at + layout.signature.len(), layout) {
            Ok(pools) => {
                if found.is_some() {
                    return Err(Error::Corrupt(
                        "game_db: name pools not found (their signature is missing or not unique)"
                            .into(),
                    ));
                }
                found = Some(pools);
            }
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
    }
    found.ok_or_else(|| {
        first_error.unwrap_or_else(|| {
            Error::Corrupt(
                "game_db: name pools not found (their signature is missing or not unique)".into(),
            )
        })
    })
}

/// Every signature occurrence that scales to the layout's signature. Capacity words can
/// grow together, so a candidate scales when the three capacity words are the layout's
/// words times one scale factor and the other words match after the unchecked bytes are
/// ignored; every candidate still has to hold three checked pools.
fn signature_candidates(buf: &[u8], layout: &NamePoolLayout) -> Vec<usize> {
    let signature = layout.signature;
    let mut hits = Vec::new();
    if layout.max_signature_scale == 1 && layout.unchecked_signature_bytes.is_empty() {
        for_each_match(buf, signature, 0, buf.len(), &mut |at| {
            hits.push(at);
            true
        });
        return hits;
    }
    let words = [
        u32::from_le_bytes(signature[0..4].try_into().expect("4 bytes")),
        u32::from_le_bytes(signature[4..8].try_into().expect("4 bytes")),
        u32::from_le_bytes(signature[8..12].try_into().expect("4 bytes")),
        u32::from_le_bytes(signature[12..16].try_into().expect("4 bytes")),
        u32::from_le_bytes(signature[16..20].try_into().expect("4 bytes")),
        u32::from_le_bytes(signature[20..24].try_into().expect("4 bytes")),
    ];
    // The reference searches for a prefix through the first unchecked byte, so a stored
    // byte at or before that position can never be the thing that fails the candidate.
    let prefix_end =
        8usize.min(*layout.unchecked_signature_bytes.iter().min().unwrap_or(&8) as usize);
    if words[3] == 0 {
        return hits;
    }
    for_each_match(buf, &signature[..prefix_end], 0, buf.len(), &mut |at| {
        if signature_at_is_valid(buf, at, signature, prefix_end, layout, &words) {
            hits.push(at);
        }
        true
    });
    hits
}

fn pool_overrun(pool_name: &'static str) -> Error {
    Error::Corrupt(format!(
        "game_db: the {pool_name} pool runs past the end of the section"
    ))
}

fn pool_mismatch(
    pool_name: &'static str,
    index: u32,
    id: u32,
    length: u32,
    layout: &NamePoolLayout,
) -> Error {
    if id != index {
        Error::Corrupt(format!(
            "game_db: entry {index} of the {pool_name} pool has id {id}"
        ))
    } else {
        Error::Corrupt(format!(
            "game_db: entry {index} of the {pool_name} pool is {length} bytes long, more than \
             the {} allowed",
            layout.max_name_bytes
        ))
    }
}

/// Walk one pool starting at its entry count; return its index and the offset after it.
fn index_pool(
    buf: &[u8],
    count_word_at: usize,
    layout: &NamePoolLayout,
    pool_name: &'static str,
) -> Result<(PoolIndex, usize)> {
    let Some(entry_count) = u32_at(buf, count_word_at) else {
        return Err(pool_overrun(pool_name));
    };
    let mut position = count_word_at + 4;
    if position > buf.len() {
        return Err(pool_overrun(pool_name));
    }
    if entry_count as usize * 8 > buf.len() - position {
        return Err(Error::Corrupt(format!(
            "game_db: the {pool_name} pool claims {entry_count} entries, more than the rest of \
             the section can hold"
        )));
    }
    let mut entry_offsets = Vec::with_capacity(entry_count as usize);
    let last_header_start = buf.len().saturating_sub(8);
    for entry_index in 0..entry_count {
        if position > last_header_start {
            return Err(pool_overrun(pool_name));
        }
        let (Some(entry_id), Some(name_length)) =
            (u32_at(buf, position), u32_at(buf, position + 4))
        else {
            return Err(pool_overrun(pool_name));
        };
        if entry_id != entry_index || name_length > layout.max_name_bytes as u32 {
            return Err(pool_mismatch(
                pool_name,
                entry_index,
                entry_id,
                name_length,
                layout,
            ));
        }
        entry_offsets.push(position + 4);
        position += 8 + name_length as usize;
    }
    if position > buf.len() {
        return Err(pool_overrun(pool_name));
    }
    Ok((
        PoolIndex {
            entry_offsets,
            pool_name,
        },
        position,
    ))
}

fn read_pools(buf: &[u8], cursor: usize, layout: &NamePoolLayout) -> Result<NamePools> {
    let (first_names, cursor) = index_pool(buf, cursor, layout, "first names")?;
    let (surnames, cursor) = index_pool(buf, cursor, layout, "surnames")?;
    let (common_names, cursor) = index_pool(buf, cursor, layout, "common names")?;
    Ok(NamePools {
        first_names,
        surnames,
        common_names,
        end_offset: cursor,
    })
}

/// Every accepted player record's offset, pindex and uid, in ascending record offset.
#[derive(Debug)]
pub struct PlayerRecords {
    pub record_offsets: Vec<u64>,
    pub pindexes: Vec<u32>,
    pub uids: Vec<u32>,
    /// How many records were found only by the completeness pass.
    pub markerless_count: usize,
}

/// Scan `game_db` for player records with both the marker and completeness passes.
pub fn locate_player_records(
    buf: &[u8],
    name_pools_end: usize,
    layout: &PlayerRecordLayout,
) -> Result<PlayerRecords> {
    let buffer_length = buf.len() as i64;
    let mut candidates: Vec<(i64, u32, u32)> = Vec::with_capacity(90_000);
    let mut overrun: Option<Error> = None;
    let mut marker_offsets = HashSet::with_capacity(90_000);
    scan_marker_candidates(
        buf,
        layout,
        buffer_length,
        &mut candidates,
        &mut marker_offsets,
        &mut overrun,
    );
    if let Some(error) = overrun {
        return Err(error);
    }
    let markerless = scan_completeness_candidates(buf, name_pools_end, layout, &marker_offsets)?;
    let markerless_count = markerless.len();
    candidates.extend(markerless);
    build_player_records(candidates, markerless_count)
}

/// Every record found by the marker anchor, in the order the anchor is found.
///
/// The scan looks for the marker's third byte: in the registered layouts it is by far the
/// rarest of the four, so the word-at-a-time pass only ever stops at a fraction of the
/// false leads a scan on the first byte would visit. `accept_candidate` decides whether a
/// hit really is a record.
fn scan_marker_candidates(
    buf: &[u8],
    layout: &PlayerRecordLayout,
    buffer_length: i64,
    candidates: &mut Vec<(i64, u32, u32)>,
    marker_offsets: &mut HashSet<u64>,
    overrun: &mut Option<Error>,
) {
    let marker = layout.marker;
    if marker.len() != 4 {
        // Fall back to a first-byte scan for a marker of another shape.
        for_each_match(buf, marker, 0, buf.len(), &mut |hit| {
            let record_offset = hit as i64 - layout.marker_offset;
            if let Some((pindex, uid)) = accept_candidate(buf, record_offset, layout, true) {
                if record_offset + layout.decode_extent > buffer_length {
                    *overrun = Some(record_overrun());
                    return false;
                }
                marker_offsets.insert(record_offset as u64);
                candidates.push((record_offset, pindex, uid));
            }
            true
        });
        return;
    }
    let fill = marker[2] as u64 * BYTE_ONES;
    let mut position = 0;
    while position + 8 <= buf.len() {
        let word = u64::from_le_bytes(buf[position..position + 8].try_into().expect("8 bytes"));
        let mut mask = zero_byte_mask(word ^ fill);
        while mask != 0 {
            let middle = position + (mask.trailing_zeros() >> 3) as usize;
            mask &= mask - 1;
            if marker_at(buf, middle, marker) {
                let record_offset = (middle - 2) as i64 - layout.marker_offset;
                if let Some((pindex, uid)) = accept_candidate(buf, record_offset, layout, true) {
                    if record_offset + layout.decode_extent > buffer_length {
                        *overrun = Some(record_overrun());
                        return;
                    }
                    marker_offsets.insert(record_offset as u64);
                    candidates.push((record_offset, pindex, uid));
                }
            }
        }
        position += 8;
    }
    while position < buf.len() {
        if marker_at(buf, position, marker) {
            let record_offset = (position - 2) as i64 - layout.marker_offset;
            if let Some((pindex, uid)) = accept_candidate(buf, record_offset, layout, true) {
                if record_offset + layout.decode_extent > buffer_length {
                    *overrun = Some(record_overrun());
                    return;
                }
                marker_offsets.insert(record_offset as u64);
                candidates.push((record_offset, pindex, uid));
            }
        }
        position += 1;
    }
}

/// Whether the four-byte marker straddles `middle`, the position of its third byte.
#[inline]
fn marker_at(buf: &[u8], middle: usize, marker: &[u8]) -> bool {
    middle >= 2
        && buf[middle - 2] == marker[0]
        && buf[middle - 1] == marker[1]
        && buf.get(middle + 1) == Some(&marker[3])
}

/// Sort, check and collect the merged marker and completeness candidates.
///
/// A repeated pindex or uid means the scan accepted the same record twice, which means
/// the layout misreads this build; it is an error, not a row to deduplicate.
fn build_player_records(
    mut candidates: Vec<(i64, u32, u32)>,
    markerless_count: usize,
) -> Result<PlayerRecords> {
    candidates.sort_by_key(|candidate| candidate.0);
    if candidates.is_empty() {
        return Err(Error::Corrupt(
            "game_db: no player records found (the layout may not fit this build)".into(),
        ));
    }
    let mut seen_pindexes = HashSet::with_capacity(candidates.len());
    let mut seen_uids = HashSet::with_capacity(candidates.len());
    for &(_, pindex, uid) in &candidates {
        if !seen_pindexes.insert(pindex) {
            return Err(Error::Corrupt(format!(
                "game_db: pindex {pindex} appears in two player records"
            )));
        }
        if !seen_uids.insert(uid) {
            return Err(Error::Corrupt(format!(
                "game_db: player uid {uid} appears in two player records"
            )));
        }
    }
    let mut record_offsets = Vec::with_capacity(candidates.len());
    let mut pindexes = Vec::with_capacity(candidates.len());
    let mut uids = Vec::with_capacity(candidates.len());
    for (offset, pindex, uid) in candidates {
        record_offsets.push(offset as u64);
        pindexes.push(pindex);
        uids.push(uid);
    }
    Ok(PlayerRecords {
        record_offsets,
        pindexes,
        uids,
        markerless_count,
    })
}

/// Whether the name pool signature is valid at `at`: its unchecked bytes ignored, the
/// capacity words must scale together and everything else must match exactly.
#[inline]
fn signature_at_is_valid(
    buf: &[u8],
    at: usize,
    signature: &[u8],
    prefix_end: usize,
    layout: &NamePoolLayout,
    words: &[u32; 6],
) -> bool {
    if at + signature.len() > buf.len()
        || &buf[at..at + prefix_end] != &signature[..prefix_end]
        || words[3] == 0
    {
        return false;
    }
    let stored = &buf[at..at + signature.len()];
    let mut stored_words = [0u32; 6];
    for (index, word) in stored_words.iter_mut().enumerate() {
        let mut bytes = [0u8; 4];
        for (byte_index, byte) in bytes.iter_mut().enumerate() {
            let byte_at = index * 4 + byte_index;
            *byte = if layout.unchecked_signature_bytes.contains(&(byte_at as i64)) {
                0
            } else {
                stored[byte_at]
            };
        }
        *word = u32::from_le_bytes(bytes);
    }
    let (scale, remainder) = (stored_words[3] / words[3], stored_words[3] % words[3]);
    remainder == 0
        && (1..=layout.max_signature_scale).contains(&(scale as i64))
        && stored_words[0] == words[0]
        && stored_words[1] == words[1]
        && stored_words[2] == words[2] * scale
        && stored_words[3] == words[3] * scale
        && stored_words[4] == words[4] * scale
        && stored_words[5] == words[5]
}

fn record_overrun() -> Error {
    Error::Corrupt("game_db: a player record runs past the end of the section".into())
}

/// Check one candidate; return (pindex, uid) when every acceptance check holds, else None.
///
/// Identity checks run first: the uid and its copy must both be set, and a pair that
/// disagrees counts only when the object kind marks the record as an allocated player. The
/// ability and reputation bounds then apply, with edited records allowed past the unedited
/// maxima only when the layout carries edited maxima and the doubled uid plus the object
/// kind still mark the record. `check_pattern` is false for completeness-pass candidates,
/// whose ratings and attribute bytes the pattern has already validated at this position.
fn accept_candidate(
    buf: &[u8],
    record_offset: i64,
    layout: &PlayerRecordLayout,
    check_pattern: bool,
) -> Option<(u32, u32)> {
    let buffer_length = buf.len() as i64;
    let header_start = record_offset + layout.pindex_offset;
    let checks_end = record_offset
        + (layout.attributes_offset + layout.attribute_count).max(layout.object_kind_offset + 1);
    if header_start < 0
        || record_offset + layout.object_kind_offset < 0
        || checks_end > buffer_length
    {
        return None;
    }
    let at = |offset: i64| (record_offset + offset) as usize;
    // uid and its copy sit side by side, so one 8-byte read serves both identity checks.
    let uid_word = u64::from_le_bytes(
        buf.get(at(layout.uid_offset)..at(layout.uid_offset) + 8)?
            .try_into()
            .ok()?,
    );
    let uid = uid_word as u32;
    let uid_copy = (uid_word >> 32) as u32;
    if uid == 0 || uid == MISSING_REFERENCE || uid_copy == 0 || uid_copy == MISSING_REFERENCE {
        return None;
    }
    let kind = buf[at(layout.object_kind_offset)] as i64;
    if uid != uid_copy
        && ((uid as i64) < layout.allocated_uid_minimum || !layout.player_kinds.contains(&kind))
    {
        return None;
    }
    let current_ability = u16_at(buf, at(layout.current_ability_offset))? as i64;
    let potential_ability = i16_at(buf, at(layout.potential_ability_offset))? as i64;
    let (lowest_ability, mut highest_ability) = layout.current_ability_range;
    let (lowest_potential, mut highest_potential) = layout.potential_ability_range;
    let attributes_start = at(layout.attributes_offset);
    let attributes = &buf[attributes_start..attributes_start + layout.attribute_count as usize];
    let max_attribute = attributes.iter().copied().max().unwrap_or(0) as i64;
    let needs_edited_ranges = current_ability > highest_ability
        || potential_ability > highest_potential
        || max_attribute > layout.attribute_range.1;
    if needs_edited_ranges {
        let Some(edited_ability) = layout.edited_ability_maximum else {
            return None;
        };
        if layout.edited_attribute_maximum.is_none()
            || uid != uid_copy
            || !layout.player_kinds.contains(&kind)
        {
            return None;
        }
        highest_ability = edited_ability;
        highest_potential = edited_ability;
    }
    if !(lowest_ability <= current_ability && current_ability <= highest_ability)
        || !(lowest_potential <= potential_ability && potential_ability <= highest_potential)
    {
        return None;
    }
    let bucket = buf[at(layout.reputation_bucket_offset)] as i64;
    let (lowest_bucket, highest_bucket) = layout.reputation_bucket_range;
    if !(lowest_bucket <= bucket && bucket <= highest_bucket) {
        return None;
    }
    if check_pattern && !completeness_pattern_at(buf, at(layout.ratings_offset), layout) {
        return None;
    }
    let pindex = u32_at(buf, at(layout.pindex_offset))?;
    Some((pindex, uid))
}

/// The attribute range the completeness pattern accepts: the stored range widened to the
/// edited maximum when the layout has one, since edited records may store past it.
fn scan_attribute_range(layout: &PlayerRecordLayout) -> (i64, i64) {
    let (lowest, highest) = layout.attribute_range;
    (
        lowest,
        highest.max(layout.edited_attribute_maximum.unwrap_or(highest)),
    )
}

/// Whether the 69-byte ratings-then-attributes pattern matches at `at`.
fn completeness_pattern_at(buf: &[u8], at: usize, layout: &PlayerRecordLayout) -> bool {
    let (rating_lowest, rating_highest) = layout.rating_range;
    let (attribute_lowest, attribute_highest) = scan_attribute_range(layout);
    let ratings_count = layout.ratings_count as usize;
    let attributes_count = layout.attribute_count as usize;
    let in_rating = |byte: u8| rating_lowest <= byte as i64 && byte as i64 <= rating_highest;
    let in_attribute =
        |byte: u8| attribute_lowest <= byte as i64 && byte as i64 <= attribute_highest;
    buf.get(at..at + ratings_count)
        .is_some_and(|ratings| ratings.iter().copied().all(in_rating))
        && buf
            .get(at + ratings_count..at + ratings_count + attributes_count)
            .is_some_and(|attributes| attributes.iter().copied().all(in_attribute))
}

/// Every record found by the completeness pattern, offset ascending.
///
/// The reference bounds the exact search to maximal runs of bytes in the hull of the rating
/// and attribute ranges, because a true pattern match's bytes are all inside that hull.
/// This scan finds those runs the cheap way: a hull run of at least the pattern length
/// always holds some 8-aligned word whose eight bytes are all inside the hull, so scanning
/// the region word by word for full-hull words — never per byte — finds every candidate
/// run, and each stretch of full-hull words is then expanded byte by byte to the maximal
/// run. Only those (rare) runs are ever looked at in detail.
fn scan_completeness_candidates(
    buf: &[u8],
    name_pools_end: usize,
    layout: &PlayerRecordLayout,
    marker_offsets: &HashSet<u64>,
) -> Result<Vec<(i64, u32, u32)>> {
    emit_hull_stretches(
        buf,
        name_pools_end,
        layout,
        &hull_stretches(buf, layout, name_pools_end),
        marker_offsets,
    )
}

/// The maximal stretches of 8-aligned words whose eight bytes all lie inside the hull.
///
/// A hull run of at least the pattern length always holds at least one such word, so
/// these stretches are exactly what the candidate runs grow out of.
fn hull_stretches(buf: &[u8], layout: &PlayerRecordLayout, from: usize) -> Vec<(u64, u64)> {
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let (rating_lowest, rating_highest) = layout.rating_range;
    let (attribute_lowest, attribute_highest) = scan_attribute_range(layout);
    let hull_lowest = rating_lowest.min(attribute_lowest);
    let hull_highest = rating_highest.max(attribute_highest);
    // The SWAR "byte in range" test below is exact for 1 <= low <= high < 128, which both
    // registered layouts keep within; the scan asserts it rather than silently
    // misclassifying a future layout.
    assert!(hull_lowest >= 1 && hull_highest < 128);
    let mut stretches = Vec::new();
    let mut stretch_start: Option<u64> = None;
    let mut position = from.min(buf.len());
    while position + 8 <= buf.len() {
        let word = u64::from_le_bytes(buf[position..position + 8].try_into().expect("8 bytes"));
        // Per lane: byte >= low, byte <= high, via lane_ge's exact lane arithmetic.
        let hull = lane_ge(word, hull_lowest as u64) & !lane_ge(word, hull_highest as u64 + 1);
        if hull == HIGH {
            stretch_start.get_or_insert(position as u64);
        } else if let Some(start) = stretch_start.take() {
            stretches.push((start, position as u64));
        }
        position += 8;
    }
    if let Some(start) = stretch_start.take() {
        stretches.push((start, position as u64));
    }
    stretches
}

/// Expand each full-hull stretch to its maximal run and emit the records the run's rating
/// sub-runs hold. A stretch is expanded byte by byte; only the runs long enough to hold
/// the ratings-then-attributes pattern are looked at in detail, so the scan never walks
/// the whole region byte by byte.
fn emit_hull_stretches(
    buf: &[u8],
    name_pools_end: usize,
    layout: &PlayerRecordLayout,
    stretches: &[(u64, u64)],
    marker_offsets: &HashSet<u64>,
) -> Result<Vec<(i64, u32, u32)>> {
    let ratings_count = layout.ratings_count as u64;
    let minimum_run_length = ratings_count + layout.attribute_count as u64;
    let (rating_lowest, rating_highest) = layout.rating_range;
    let (attribute_lowest, attribute_highest) = scan_attribute_range(layout);
    let hull_lowest = rating_lowest.min(attribute_lowest);
    let hull_highest = rating_highest.max(attribute_highest);
    let hull_lowest_byte = hull_lowest as u8;
    let hull_highest_byte = hull_highest as u8;
    let rating_lowest_byte = rating_lowest as u8;
    let rating_highest_byte = rating_highest as u8;
    let in_hull = |byte: u8| byte >= hull_lowest_byte && byte <= hull_highest_byte;

    let mut candidates: Vec<(i64, u32, u32)> = Vec::new();
    let mut rating_runs: Vec<(u64, u64)> = Vec::new();
    for &(stretch_start, stretch_end) in stretches {
        // The run starts no earlier than the name pools' end: the reference only scans
        // the region after the pools, so a stretch inside the pools region is either a
        // no-op or the tail of a run that properly begins at the pools' end.
        let mut run_start = stretch_start;
        while run_start > name_pools_end as u64 && in_hull(buf[(run_start - 1) as usize]) {
            run_start -= 1;
        }
        let mut run_end = stretch_end;
        while run_end < buf.len() as u64 && in_hull(buf[run_end as usize]) {
            run_end += 1;
        }
        if run_end - run_start < minimum_run_length {
            continue;
        }
        let mut rating_start: Option<u64> = None;
        for position in run_start..run_end {
            let byte = buf[position as usize];
            if byte >= rating_lowest_byte && byte <= rating_highest_byte {
                rating_start.get_or_insert(position);
            } else if let Some(start) = rating_start.take() {
                rating_runs.push((start, position));
            }
        }
        if let Some(start) = rating_start.take() {
            rating_runs.push((start, run_end));
        }
        emit_completeness_run(
            (run_start, run_end),
            &mut rating_runs,
            minimum_run_length,
            ratings_count,
            buf,
            layout,
            marker_offsets,
            &mut candidates,
        )?;
    }
    Ok(candidates)
}

/// Emit the candidates of one maximal hull run, reading its collected rating sub-runs.
///
/// The reference searches each run with a regex finditer, which yields non-overlapping
/// matches: after a match at `start`, the next search resumes at start + 69, so a match
/// that begins inside the previous match is never seen.
fn emit_completeness_run(
    run: (u64, u64),
    rating_runs: &mut Vec<(u64, u64)>,
    minimum_run_length: u64,
    ratings_count: u64,
    buf: &[u8],
    layout: &PlayerRecordLayout,
    marker_offsets: &HashSet<u64>,
    candidates: &mut Vec<(i64, u32, u32)>,
) -> Result<()> {
    if run.1 - run.0 < minimum_run_length {
        rating_runs.clear();
        return Ok(());
    }
    let (attribute_lowest, attribute_highest) = scan_attribute_range(layout);
    let mut search_from = run.0;
    for &(sub_run_start, sub_run_end) in rating_runs.iter() {
        if sub_run_end - sub_run_start < ratings_count {
            continue;
        }
        let latest_start = (sub_run_end - ratings_count).min(run.1 - minimum_run_length);
        let mut matched = None;
        for start in search_from.max(sub_run_start)..=latest_start {
            // Both registered layouts put the attribute range around the hull, so this
            // window check passes; it stays for a layout whose ranges do not nest.
            let attributes =
                &buf[(start + ratings_count) as usize..(start + minimum_run_length) as usize];
            if attributes
                .iter()
                .copied()
                .all(|byte| attribute_lowest <= byte as i64 && byte as i64 <= attribute_highest)
            {
                matched = Some(start);
                break;
            }
        }
        let Some(start) = matched else {
            continue;
        };
        search_from = start + minimum_run_length;
        let record_offset = start as i64 - layout.ratings_offset;
        if marker_offsets.contains(&(record_offset as u64)) {
            continue;
        }
        if let Some((pindex, uid)) = accept_candidate(buf, record_offset, layout, false) {
            if record_offset + layout.decode_extent > buf.len() as i64 {
                return Err(record_overrun());
            }
            candidates.push((record_offset, pindex, uid));
        }
    }
    rating_runs.clear();
    Ok(())
}

/// The (offset, database Unique ID) of the unique header closing a person object, or None.
///
/// It is the doubled uid of the sound header that carries `person_id + 1`, the id the
/// save's references use for him, and that closes his object.
///
/// Pre-seeded database persons are stored in ascending uid order, so a unique doubled-uid
/// header strictly above `uid_floor` and not above `uid_ceiling` (when set) wins; two or
/// more headers inside that monotonic window are ambiguous and return `None`.
///
/// Dynamically allocated persons (such as NewGens and generated staff) are still stored in
/// ascending `person_id` order, but their uids can run non-monotonically across adjacent
/// objects — including `uid < uid_floor` (e.g. `uid_floor - 1`) or `uid > uid_ceiling` when
/// an intervening non-player object crosses a non-monotonic boundary. When no header passes
/// the monotonic window, a unique valid doubled-uid header (`uid != 0`,
/// `uid != MISSING_REFERENCE`, `uid != uid_floor`) in `[search_start, search_end)` is
/// accepted; two or more candidates remain ambiguous and return `None`.
pub fn closing_person_header(
    buf: &[u8],
    person_id: u32,
    search_start: usize,
    search_end: usize,
    uid_floor: u32,
    uid_ceiling: Option<u32>,
) -> Option<(usize, u32)> {
    if person_id == MISSING_REFERENCE || search_start >= search_end {
        return None;
    }
    let needle = (person_id + 1).to_le_bytes();
    let last_start = buf.len().saturating_sub(12);
    let mut strict: Option<(usize, u32)> = None;
    let mut strict_ambiguous = false;
    let mut fallback: Option<(usize, u32)> = None;
    let mut fallback_ambiguous = false;
    for_each_match(
        buf,
        &needle,
        search_start.min(buf.len()),
        search_end,
        &mut |hit| {
            if hit > last_start {
                return true;
            }
            let (Some(uid), Some(uid_copy)) = (u32_at(buf, hit + 4), u32_at(buf, hit + 8)) else {
                return true;
            };
            if uid != uid_copy || uid == 0 || uid == MISSING_REFERENCE || uid == uid_floor {
                return true;
            }
            if fallback.is_some() {
                fallback_ambiguous = true;
            } else {
                fallback = Some((hit, uid));
            }
            if uid > uid_floor && uid_ceiling.is_none_or(|ceiling| uid <= ceiling) {
                if strict.is_some() {
                    strict_ambiguous = true;
                    return false;
                }
                strict = Some((hit, uid));
            }
            true
        },
    );
    if strict_ambiguous {
        return None;
    }
    if strict.is_some() {
        return strict;
    }
    if fallback_ambiguous { None } else { fallback }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layouts::{fm26, fm27};

    use super::fixtures::{synthetic_game_db, write_record, write_u16};

    #[test]
    fn name_pools_are_located_and_decoded() {
        let buf = synthetic_game_db(256);
        let pools = locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        assert_eq!(pools.first_names.name_at(&buf, 0).unwrap(), Some("John"));
        assert_eq!(pools.first_names.name_at(&buf, 1).unwrap(), Some("Jane"));
        assert_eq!(pools.surnames.name_at(&buf, 0).unwrap(), Some("Smith"));
        assert_eq!(pools.common_names.name_at(&buf, 0).unwrap(), None);
        assert_eq!(pools.first_names.name_at(&buf, 2).unwrap(), None);
        assert_eq!(
            pools.first_names.name_at(&buf, MISSING_REFERENCE).unwrap(),
            None
        );
        // The end of the pools is the first byte after the common pool's count word.
        let common_count_at = pools.end_offset - 4;
        assert_eq!(
            u32_at(&buf, common_count_at),
            Some(0),
            "the common pool count sits just before the end offset"
        );
    }

    #[test]
    fn a_blank_name_is_missing_not_a_name() {
        let mut buf = synthetic_game_db(256);
        let pools = locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        // Empty the "John" entry's text but keep the entry.
        let john_length_at = pools.first_names.entry_offsets[0];
        buf[john_length_at..john_length_at + 4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(pools.first_names.name_at(&buf, 0).unwrap(), None);
    }

    #[test]
    fn the_marker_pass_finds_records_and_rejects_bad_ranges() {
        let mut buf = synthetic_game_db(4096);
        let base = 4096;
        buf.resize(base + 1024, 0);
        write_record(&mut buf, base);
        let pools = locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        let records = locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS).unwrap();
        assert_eq!(records.record_offsets, vec![base as u64]);
        assert_eq!(records.pindexes, vec![777]);
        assert_eq!(records.uids, vec![1000]);
        assert_eq!(records.markerless_count, 0);

        // Current ability above the edited maximum cannot be accepted, even edited.
        write_u16(&mut buf, base, 300);
        let pools = locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        assert!(locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS).is_err());
        write_u16(&mut buf, base, 140);

        // A reputation bucket past the range is rejected.
        buf[base + 8] = 250;
        let pools = locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        assert!(locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS).is_err());
    }

    #[test]
    fn the_completeness_pass_finds_a_record_the_marker_misses() {
        let mut buf = synthetic_game_db(4096);
        let base = 4096;
        buf.resize(base + 1024, 0);
        write_record(&mut buf, base);
        buf[base + 102..base + 106].fill(0); // no marker
        let pools = locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        let records = locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS).unwrap();
        assert_eq!(records.record_offsets, vec![base as u64]);
        assert_eq!(records.markerless_count, 1);
    }

    #[test]
    fn a_run_shorter_than_the_pattern_holds_no_record() {
        // 68 hull bytes in a row: below the 15+54 pattern length, so the completeness pass
        // must not even consider it.
        let mut buf = synthetic_game_db(4096);
        buf.resize(4096 + 200, 0);
        let base = 4096;
        write_record(&mut buf, base);
        buf[base + 102..base + 106].fill(0); // no marker
        buf[base + 24..base + 93].fill(7); // ratings and attributes in range: 69 bytes
        // Cut the run to 68 bytes by breaking the hull with a zero byte.
        buf[base + 92] = 0;
        let pools = locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        assert!(locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS).is_err());
    }

    #[test]
    fn a_duplicate_uid_is_an_error() {
        let mut buf = synthetic_game_db(4096);
        buf.resize(4096 + 2048, 0);
        for base in [4096, 5120] {
            write_record(&mut buf, base);
        }
        let pools = locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        let error = locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("appears in two player records"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn an_accepted_record_past_the_end_is_an_error() {
        // A record whose decode extent (122) runs past the buffer: the acceptance checks
        // read only 93 bytes past the record start, so they pass; the overrun check after
        // acceptance must fail loudly instead.
        let mut buf = synthetic_game_db(100);
        buf.resize(210, 0);
        write_record(&mut buf, 100);
        let pools = locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        let error = locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("runs past the end of the section"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn closing_headers_need_exactly_one_valid_doubled_uid() {
        let mut buf = vec![0u8; 256];
        let write_header = |buf: &mut [u8], at: usize, id: u32, uid: u32| {
            buf[at..at + 4].copy_from_slice(&id.to_le_bytes());
            buf[at + 4..at + 8].copy_from_slice(&uid.to_le_bytes());
            buf[at + 8..at + 12].copy_from_slice(&uid.to_le_bytes());
        };
        write_header(&mut buf, 40, 778, 2000);
        assert_eq!(
            closing_person_header(&buf, 777, 0, 256, 1000, None),
            Some((40, 2000))
        );
        // A uid equal to the person's own opening header does not close him.
        assert_eq!(closing_person_header(&buf, 777, 0, 256, 2000, None), None);
        // Two valid monotonic headers: ambiguous, so None.
        write_header(&mut buf, 80, 778, 2001);
        assert_eq!(closing_person_header(&buf, 777, 0, 256, 1000, None), None);
        // A ceiling cuts the second header out, making the first unique again.
        assert_eq!(
            closing_person_header(&buf, 777, 0, 256, 1000, Some(2000)),
            Some((40, 2000))
        );
    }

    #[test]
    fn closing_headers_accept_unique_non_monotonic_doubled_uid_and_stay_fail_closed() {
        let write_header = |buf: &mut [u8], at: usize, id: u32, uid: u32| {
            buf[at..at + 4].copy_from_slice(&id.to_le_bytes());
            buf[at + 4..at + 8].copy_from_slice(&uid.to_le_bytes());
            buf[at + 8..at + 12].copy_from_slice(&uid.to_le_bytes());
        };

        // Descending NewGen case: unique_id == uid_floor - 1 with next_uid < uid_floor.
        let mut buf = vec![0u8; 256];
        write_header(&mut buf, 48, 901, 2_100_000_099);
        assert_eq!(
            closing_person_header(&buf, 900, 0, 256, 2_100_000_100, Some(2_100_000_099)),
            Some((48, 2_100_000_099))
        );
        // Descending with an intervening object whose closing uid sits below next_uid.
        assert_eq!(
            closing_person_header(&buf, 900, 0, 256, 2_100_000_500, Some(2_100_000_200)),
            Some((48, 2_100_000_099))
        );
        // Non-monotonic ceiling: next_uid > uid_floor, yet unique closing uid > next_uid.
        assert_eq!(
            closing_person_header(&buf, 900, 0, 256, 2_100_000_010, Some(2_100_000_050)),
            Some((48, 2_100_000_099))
        );

        // Zero, MISSING_REFERENCE, and equal-to-floor doubled headers are ignored and do not
        // poison a unique valid non-monotonic closing header.
        write_header(&mut buf, 16, 901, 0);
        write_header(&mut buf, 32, 901, MISSING_REFERENCE);
        write_header(&mut buf, 64, 901, 2_100_000_100);
        assert_eq!(
            closing_person_header(&buf, 900, 0, 256, 2_100_000_100, Some(2_100_000_099)),
            Some((48, 2_100_000_099))
        );

        // A strict monotonic header still wins over a stray non-monotonic header in the window.
        let mut mixed = vec![0u8; 256];
        write_header(&mut mixed, 32, 901, 500);
        write_header(&mut mixed, 64, 901, 1500);
        assert_eq!(
            closing_person_header(&mixed, 900, 0, 256, 1000, Some(2000)),
            Some((64, 1500))
        );

        // Two non-monotonic candidates with no strict match: ambiguous, must return None.
        let mut ambiguous = vec![0u8; 256];
        write_header(&mut ambiguous, 32, 901, 2_100_000_099);
        write_header(&mut ambiguous, 64, 901, 2_100_000_098);
        assert_eq!(
            closing_person_header(&ambiguous, 900, 0, 256, 2_100_000_100, Some(2_100_000_099)),
            None
        );

        // Zero-only or MISSING_REFERENCE-only headers never match.
        let mut invalid_only = vec![0u8; 128];
        write_header(&mut invalid_only, 16, 901, 0);
        write_header(&mut invalid_only, 48, 901, MISSING_REFERENCE);
        assert_eq!(
            closing_person_header(&invalid_only, 900, 0, 128, 2_100_000_100, None),
            None
        );

        // Two strict monotonic candidates must never fall back to another candidate.
        let mut two_strict = vec![0u8; 256];
        write_header(&mut two_strict, 16, 901, 1500);
        write_header(&mut two_strict, 48, 901, 1600);
        write_header(&mut two_strict, 80, 901, 500);
        assert_eq!(
            closing_person_header(&two_strict, 900, 0, 256, 1000, Some(2000)),
            None
        );
    }

    #[test]
    fn the_swar_lane_tests_are_exact_for_every_byte_value() {
        // The scans trust lane_ge and zero_byte_mask to classify all eight lanes of a word
        // exactly; a lane the subtraction trick misjudges would silently move run
        // boundaries or invent record leads. Check both against the plain per-byte
        // definitions for every single-byte value at every lane, then one borrow-chain
        // prone word.
        for value in 0u64..=255 {
            for lane in 0..8 {
                let word = value << (8 * lane);
                let bit = 1u64 << (7 + 8 * lane);
                let expected_ge = |n: u64| (value >= n) as u64 * bit;
                let expected_zero = (value == 0) as u64 * bit;
                assert_eq!(
                    lane_ge(word, 1) & bit,
                    expected_ge(1),
                    "ge(1) lane {lane} of {value}"
                );
                assert_eq!(
                    lane_ge(word, 21) & bit,
                    expected_ge(21),
                    "ge(21) lane {lane} of {value}"
                );
                assert_eq!(
                    lane_ge(word, 126) & bit,
                    expected_ge(126),
                    "ge(126) lane {lane} of {value}"
                );
                assert_eq!(
                    zero_byte_mask(word) & bit,
                    expected_zero,
                    "zero lane {lane} of {value}"
                );
            }
        }
        let word = u64::from_le_bytes([0x00, 0x01, 0x80, 0xC6, 0xFF, 0x46, 0x7F, 0xFE]);
        let expected: [bool; 8] = [true, false, false, false, false, false, false, false];
        for lane in 0..8 {
            assert_eq!(
                zero_byte_mask(word) & (1u64 << (7 + 8 * lane)) != 0,
                expected[lane],
                "zero mask lane {lane}"
            );
        }
    }

    #[test]
    fn for_each_match_reports_overlapping_occurrences() {
        let buf = b"aaaa";
        let mut hits = Vec::new();
        for_each_match(buf, b"aa", 0, buf.len(), &mut |at| {
            hits.push(at);
            true
        });
        assert_eq!(hits, vec![0, 1, 2]);
        // A stop request ends the scan early.
        let mut one = Vec::new();
        for_each_match(buf, b"a", 0, buf.len(), &mut |at| {
            one.push(at);
            false
        });
        assert_eq!(one, vec![0]);
    }

    #[test]
    fn both_registered_editions_share_the_record_layouts() {
        // The unregistered FM27 build on this machine borrows the fm27 module, whose player
        // record layout is the same struct as fm26's; the person blocks differ.
        assert_eq!(
            fm26::PLAYER_RECORDS.marker_offset,
            fm27::PLAYER_RECORDS.marker_offset
        );
        assert_ne!(
            fm26::PERSON_BLOCKS.personality_offset_from_birth,
            fm27::PERSON_BLOCKS.personality_offset_from_birth
        );
        assert!(fm27::PERSON_BLOCKS.require_unique_candidate);
    }
}

/// Synthetic `game_db` bytes and one player record in them, shared by the tests that need a
/// save-shaped buffer: the scan's own, and the patch's, which writes into the very fields the
/// scan reads to accept a record.
#[cfg(test)]
pub(crate) mod fixtures {
    use crate::layouts::fm27;

    /// A minimal synthetic `game_db`: the fm27 name pools with two first names and one
    /// surname, then zero padding up to `record_base`.
    pub(crate) fn synthetic_game_db(record_base: usize) -> Vec<u8> {
        let layout = &fm27::NAME_POOLS;
        let mut buf = Vec::new();
        buf.extend_from_slice(layout.signature);
        buf.extend_from_slice(&2u32.to_le_bytes()); // first names
        for (id, name) in [(0u32, b"John".as_slice()), (1, b"Jane".as_slice())] {
            buf.extend_from_slice(&id.to_le_bytes());
            buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
            buf.extend_from_slice(name);
        }
        buf.extend_from_slice(&1u32.to_le_bytes()); // surnames
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&5u32.to_le_bytes());
        buf.extend_from_slice(b"Smith");
        buf.extend_from_slice(&0u32.to_le_bytes()); // common names: none
        buf.resize(record_base, 0);
        buf
    }

    pub(crate) fn write_u16(buf: &mut [u8], at: usize, value: u16) {
        buf[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    /// Fill a record at `base` with plausible fm27 field values; the record region is
    /// zeroed first. The marker sits at base + 102; ratings and attributes are in range so
    /// both scans can find it.
    pub(crate) fn write_record(buf: &mut [u8], base: usize) {
        // The overrun test deliberately truncates the buffer, so the record's own region
        // may run past the end; only the bytes the acceptance checks read need to exist.
        let end = (base + 122).min(buf.len());
        buf[base - 19..end].fill(0);
        buf[base - 19..base - 15].copy_from_slice(&777u32.to_le_bytes()); // pindex
        buf[base - 15..base - 11].copy_from_slice(&1000u32.to_le_bytes()); // uid
        buf[base - 11..base - 7].copy_from_slice(&1000u32.to_le_bytes()); // uid copy
        buf[base - 7] = 2; // object kind: a player
        write_u16(buf, base - 6, 8000); // home reputation
        write_u16(buf, base - 4, 9000); // current reputation
        write_u16(buf, base - 2, 8500); // world reputation
        write_u16(buf, base, 140); // current ability
        write_u16(buf, base + 2, 160u16); // potential ability
        buf[base + 8] = 155; // reputation bucket
        buf[base + 16..base + 20].copy_from_slice(&555u32.to_le_bytes()); // team id
        for (index, rating) in [20, 17, 15, 14, 18, 10, 11, 12, 13, 9, 8, 7, 6, 5, 4]
            .into_iter()
            .enumerate()
        {
            buf[base + 24 + index] = rating;
        }
        for (index, byte) in buf[base + 39..base + 93].iter_mut().enumerate() {
            *byte = (index as u8 % 40) + 1; // attributes 1..=40
        }
        buf[base + 39 + 24] = 8; // raw left foot
        buf[base + 39 + 25] = 60; // raw right foot
        buf[base + 93..base + 97].copy_from_slice(&1500000u32.to_le_bytes()); // transfer value
        // club join date: day 60 of 2000.
        buf[base + 98..base + 102].copy_from_slice(&(60u32 | (2000u32 << 16)).to_le_bytes());
        buf[base + 102..base + 106].copy_from_slice(b"\x01\x00l\x07"); // marker
        if base + 112 <= buf.len() {
            write_u16(buf, base + 106, 9800); // match sharpness
            write_u16(buf, base + 110, 9900); // condition
        }
        if base + 121 < buf.len() {
            buf[base + 121] = 181; // height cm
        }
    }
}
