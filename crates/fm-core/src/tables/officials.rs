//! The `officials` table: every match official a save's match-summary objects name.
//!
//! Ported from `fmsave`'s `_save.py::_read_officials`,
//! `readers/match_summaries.py::locate_officials` and `models/officials.py`, quirks included.
//!
//! An official is not an object of his own. He is a **child of a match summary**: the counted
//! objects in the game database that hold a competition's finished matches. Those objects are
//! walked with the same grammar the fixture-score join uses — a fixed 37-byte header whose kind
//! byte and attribute runs are the search pattern, a one-byte row count, that many 24-byte match
//! rows, two counted word arrays and a closing date — and the official is read out of that
//! header. The header's own index word is the official's id **less one**, the same id space the
//! fixture calendar stores whole, so a row here joins straight onto a fixture's `referee_id`. An
//! id that lands on or past the missing-reference word names nobody and is skipped rather than
//! read.
//!
//! The name comes from a person block that sits one byte past the object's closing date. Nothing
//! searches for it: the block is framed by the caller and decoded from its start, so an object
//! whose block does not validate contributes no row and leaves every other object alone. A block
//! that fails to decode for a damaged reason is skipped the same way, which is how the reference
//! treats `CorruptSaveError` there. The name pools are located only once an object has named an
//! id to look a name up for, so a save with no summary object never pays for them.
//!
//! **Two officials with one id are one row only while they agree.** The first official per
//! referee id wins, and a later one that disagrees drops the id entirely, so a contested id never
//! shows a name the save has not settled. Rows come out in referee-id order, never in the order
//! the objects sit in the section.
//!
//! # A build this reader carries no layout for
//!
//! The reference raises `UnsupportedGameError` when the save's build has no registered referee
//! layout. An import must not stop for one table, so this reader reports **no rows** and says in
//! its summary that the layout is not registered for the build: no other build's layout is
//! borrowed to guess at the bytes, and nothing raises.

use std::collections::BTreeMap;
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, slice, u32_at};
use crate::container::{Container, Error, Result};
use crate::info::{Date, SaveInfo, decode_date};
use crate::json;
use crate::layouts::{MatchSummaryLayout, PersonBlockLayout, fm26, fm27};
use crate::persons::PersonDecoder;
use crate::scan::{MISSING_REFERENCE, for_each_match};
use crate::tables::TableRead;

/// One match official.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Official {
    /// The save-local id a fixture's `referee_id` refers to.
    pub referee_id: u32,
    /// The official's own person uid, from the summary header.
    pub person_uid: u32,
    /// The name a person block resolves, None when it resolves none.
    pub name: Option<String>,
}

impl Official {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives an `Official`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(96);
        json::object(&mut out, |out| {
            out.number("referee_id", u64::from(self.referee_id));
            out.number("person_uid", u64::from(self.person_uid));
            out.optional_text("name", self.name.as_deref());
        });
        out
    }
}

/// What one officials read counted, so a disagreement in the row set can be traced to the stage
/// that produced it.
#[derive(Debug, Default, Clone, Copy)]
pub struct OfficialsCounts {
    /// How many structurally sound summary headers the section holds.
    pub objects: u64,
    /// How many of those closed their own grammar.
    pub objects_complete: u64,
    /// How many named an id the table can carry.
    pub objects_with_official: u64,
    /// How many of those had no person block that validated.
    pub without_person: u64,
    /// Referee ids a disagreeing official dropped.
    pub contested_ids: u64,
}

/// The officials of one save.
pub struct OfficialsTable {
    pub officials: Vec<Official>,
    pub counts: OfficialsCounts,
    pub section_ms: f64,
    pub walk_ms: f64,
}

impl OfficialsTable {
    pub fn json_lines(&self) -> Vec<String> {
        self.officials.iter().map(Official::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        let counts = &self.counts;
        format!(
            "{} officials from {} match-summary objects ({} complete) in {:.1} ms: walk {:.1} ms \
             (game_db section {:.1} ms); {} objects without a person block, {} contested referee \
             ids",
            self.officials.len(),
            counts.objects,
            counts.objects_complete,
            self.section_ms + self.walk_ms,
            self.walk_ms,
            self.section_ms,
            counts.without_person,
            counts.contested_ids,
        )
    }
}

/// The two layouts an officials read needs, for one game edition.
#[derive(Debug, Clone, Copy)]
pub struct OfficialLayouts {
    pub summaries: &'static MatchSummaryLayout,
    pub person_blocks: &'static PersonBlockLayout,
}

/// The layouts of a game edition, or None for an edition this reader does not carry.
pub fn official_layouts(major: u16) -> Option<OfficialLayouts> {
    match major {
        26 => Some(OfficialLayouts {
            summaries: &fm26::MATCH_SUMMARIES,
            person_blocks: &fm26::PERSON_BLOCKS,
        }),
        27 => Some(OfficialLayouts {
            summaries: &fm27::MATCH_SUMMARIES,
            person_blocks: &fm27::PERSON_BLOCKS,
        }),
        _ => None,
    }
}

/// The layouts to read an officials table with, or None when this reader has none registered for
/// the save's build. The reference asks the same question by demanding an exact layout match for
/// the build, and raises where this returns None.
pub fn supported_layouts(info: &SaveInfo) -> Option<OfficialLayouts> {
    if !info.known_build && !info.measured_272_read_game_db() {
        return None;
    }
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(official_layouts)
}

/// What a build this reader carries no officials layout for reports: no rows, and why.
pub fn unsupported_read(info: &SaveInfo) -> TableRead {
    TableRead {
        rows: Vec::new(),
        summary: format!(
            "0 officials: the officials layout is not registered for {} build {}, so no row is \
             read (the reference raises UnsupportedGameError here)",
            info.game, info.build,
        ),
    }
}

/// A stored day of the year as a calendar date, as the reference's `decode_date` gives it.
fn date_at(game_db: &[u8], at: i64) -> Option<Date> {
    usize::try_from(at)
        .ok()
        .and_then(|at| decode_date(game_db, at as u64))
}

/// The summary-object grammar, with the header pattern's byte range derived once.
struct SummaryWalk<'a> {
    layout: &'a MatchSummaryLayout,
    /// The lowest and highest header byte the pattern constrains, counted from the header's
    /// start. Every byte outside the range may hold anything.
    first: i64,
    last: i64,
}

impl<'a> SummaryWalk<'a> {
    fn new(layout: &'a MatchSummaryLayout) -> Self {
        let mut first = layout.kind_offset;
        let mut last = layout.kind_offset;
        for offset in layout.ability_offsets {
            first = first.min(*offset);
            last = last.max(*offset + 1);
        }
        first = first.min(layout.attributes_offset);
        last = last.max(layout.attributes_offset + layout.attributes_count - 1);
        for offset in layout.flag_offsets {
            first = first.min(*offset);
            last = last.max(*offset);
        }
        SummaryWalk {
            layout,
            first,
            last,
        }
    }

    /// Whether the header at `at` holds, in its constrained run, the values a real header holds:
    /// the kind byte, an ability in range and the zero byte after it, the attribute run and the
    /// flag bytes.
    fn header_fits(&self, game_db: &[u8], at: i64) -> bool {
        let layout = self.layout;
        let (lowest_ability, highest_ability) = layout.ability_range;
        let (lowest_attribute, highest_attribute) = layout.attributes_range;
        for offset in self.first..=self.last {
            let Some(byte) = byte_at(game_db, at + offset) else {
                return false;
            };
            let fits = if offset == layout.kind_offset {
                byte == layout.kind_value as u8
            } else if layout.ability_offsets.contains(&offset) {
                (lowest_ability as u8..=highest_ability as u8).contains(&byte)
            } else if layout
                .ability_offsets
                .iter()
                .any(|ability| *ability + 1 == offset)
            {
                byte == 0
            } else if (layout.attributes_offset..layout.attributes_offset + layout.attributes_count)
                .contains(&offset)
            {
                (lowest_attribute as u8..=highest_attribute as u8).contains(&byte)
            } else if layout.flag_offsets.contains(&offset) {
                byte <= 1
            } else {
                true
            };
            if !fits {
                return false;
            }
        }
        true
    }

    /// Whether a header at `at` is sound as well as fitting: its two uid words agree and are
    /// neither zero nor the missing reference, and its trailing word holds a value a real header
    /// stores. Without this a kind byte and an attribute run would be enough to invent an object.
    fn header_is_sound(&self, game_db: &[u8], at: i64) -> bool {
        let layout = self.layout;
        let Some(uid) = u32_at(game_db, at + layout.uid_offset) else {
            return false;
        };
        if uid == 0
            || uid == MISSING_REFERENCE
            || u32_at(game_db, at + layout.uid_copy_offset) != Some(uid)
        {
            return false;
        }
        u32_at(game_db, at + layout.header_word_offset).is_some_and(|word| {
            layout
                .header_word_values
                .iter()
                .any(|value| *value as u32 == word)
        })
    }

    /// The offset just past one object's closing date, or None when its grammar does not close
    /// inside the section.
    ///
    /// The rows are counted, not searched for, so the count is the only structural evidence: an
    /// object whose rows do not all fit, whose lead byte is not the layout's, whose date is
    /// unreadable, or whose trailing arrays and closing date do not land, is not an object.
    fn object_end(&self, game_db: &[u8], at: i64, count: u8) -> Option<i64> {
        let layout = self.layout;
        let end = game_db.len() as i64;
        let mut offset = at + layout.header_bytes;
        if i64::from(count) > (end - offset) / layout.record_bytes {
            return None;
        }
        for _ in 0..count {
            if byte_at(game_db, offset + layout.lead_byte_offset)
                != Some(layout.lead_byte_value as u8)
            {
                return None;
            }
            date_at(game_db, offset + layout.date_offset)?;
            offset += layout.record_bytes;
        }
        for _ in 0..layout.trailing_array_count {
            if offset + 4 > end {
                return None;
            }
            let words = u32_at(game_db, offset)?;
            offset += 4;
            if i64::from(words) > (end - offset) / 4 {
                return None;
            }
            offset += i64::from(words) * 4;
        }
        if offset + 4 > end {
            return None;
        }
        if slice(game_db, offset, offset + 4) != Some(layout.null_date_bytes)
            && date_at(game_db, offset).is_none()
        {
            return None;
        }
        Some(offset + 4)
    }

    /// Every summary object's header offset and, where its grammar closes, where it ends.
    ///
    /// The search advances one byte past each hit unless the object it found closed, in which
    /// case it resumes after that object: two headers cannot overlap, and a body that happens to
    /// hold a second header's bytes belongs to the object that already claimed them.
    fn for_each(&self, game_db: &[u8], mut visit: impl FnMut(i64, Option<i64>)) {
        let kind = self.layout.kind_value as u8;
        let mut from = 0usize;
        while let Some(hit) = find_byte(game_db, kind, from) {
            from = hit + 1;
            // The kind byte is the lowest offset the pattern constrains in every summary layout
            // this crate carries, so the scan can look for it alone and check the rest from
            // where it lands.
            let at = hit as i64 - self.layout.kind_offset;
            if at < 0 || at + self.layout.header_bytes > game_db.len() as i64 {
                continue;
            }
            if !self.header_fits(game_db, at) || !self.header_is_sound(game_db, at) {
                continue;
            }
            let Some(count) = byte_at(game_db, at + self.layout.count_offset) else {
                continue;
            };
            let end = self.object_end(game_db, at, count);
            visit(at, end);
            if let Some(end) = end {
                from = end as usize;
            }
        }
    }
}

/// The first `needle` byte at or after `from`.
fn find_byte(game_db: &[u8], needle: u8, from: usize) -> Option<usize> {
    let mut found = None;
    for_each_match(game_db, &[needle], from, game_db.len(), &mut |at| {
        found = Some(at);
        false
    });
    found
}

/// One object that names an id, waiting for the person block beside it to be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Candidate {
    /// Where the person block a caller frames begins.
    person_at: i64,
    referee_id: u32,
    person_uid: u32,
}

/// The objects that name an id, in the order they sit in the section, and what the walk counted.
///
/// A header's index word at or past the missing reference names nobody, and an object whose
/// grammar does not close cannot say where its person block is, so neither becomes a candidate.
fn candidates(game_db: &[u8], walk: &SummaryWalk<'_>) -> (Vec<Candidate>, OfficialsCounts) {
    let layout = walk.layout;
    let mut counts = OfficialsCounts::default();
    let mut found = Vec::new();
    walk.for_each(game_db, |at, end| {
        counts.objects += 1;
        let Some(end) = end else {
            return;
        };
        counts.objects_complete += 1;
        let Some(index) = u32_at(game_db, at + layout.official_index_offset) else {
            return;
        };
        // Like every other person selector in this save format, the reference is the object
        // index plus one.
        let Some(referee_id) = index.checked_add(1) else {
            return;
        };
        if referee_id == MISSING_REFERENCE {
            return;
        }
        let Some(person_uid) = u32_at(game_db, at + layout.uid_offset) else {
            return;
        };
        counts.objects_with_official += 1;
        found.push(Candidate {
            person_at: end + layout.person_block_offset_from_end,
            referee_id,
            person_uid,
        });
    });
    (found, counts)
}

/// The rows a set of candidates decodes to, in referee-id order, and what the decode counted.
///
/// `person_at` decodes the person block framed at an offset as a name, or None where no block
/// validates there: a block that does not costs its object the row and nothing more, which is
/// what the reference's `CorruptSaveError` catch does for a damaged one.
fn build_officials(
    candidates: &[Candidate],
    mut person_at: impl FnMut(i64) -> Result<Option<Option<String>>>,
) -> Result<(Vec<Official>, u64, u64)> {
    let mut without_person = 0u64;
    let mut contested = 0u64;
    let mut by_referee_id: BTreeMap<u32, Option<Official>> = BTreeMap::new();
    for candidate in candidates {
        let name = match person_at(candidate.person_at) {
            Ok(Some(name)) => name,
            Ok(None) => {
                without_person += 1;
                continue;
            }
            // A damaged block is skipped, never fatal: the reference catches this same error.
            Err(Error::Corrupt(_)) => {
                without_person += 1;
                continue;
            }
            Err(other) => return Err(other),
        };
        let official = Official {
            referee_id: candidate.referee_id,
            person_uid: candidate.person_uid,
            name,
        };
        match by_referee_id.get_mut(&official.referee_id) {
            None => {
                by_referee_id.insert(official.referee_id, Some(official));
            }
            Some(slot) => {
                if slot.as_ref() != Some(&official) {
                    if slot.is_some() {
                        contested += 1;
                    }
                    *slot = None;
                }
            }
        }
    }
    let officials = by_referee_id.into_values().flatten().collect();
    Ok((officials, without_person, contested))
}

/// Read the officials table of one open save.
pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let info = session.info;
    let Some(layouts) = supported_layouts(info) else {
        return Ok(unsupported_read(info));
    };
    let Some(clock) = info.game_date else {
        return Err(Error::Corrupt(
            "game_db: the save's in-game date is unreadable, so person blocks and ages cannot be \
             decoded"
                .into(),
        ));
    };
    let database = session.game_db()?;
    let section_ms = database.elapsed_ms;
    let game_db = database.bytes.as_slice();
    let walk = SummaryWalk::new(layouts.summaries);
    let started = Instant::now();
    let (candidates, mut counts) = candidates(game_db, &walk);
    let (officials, without_person, contested) = if candidates.is_empty() {
        (Vec::new(), 0, 0)
    } else {
        // The decoder is built here, not before the walk: a save that has no object to name
        // anybody from never pays for the name pools or the club index.
        let clubs = &session.clubs()?.index;
        let pools = session.name_pools()?;
        let decoder = PersonDecoder::new(layouts.person_blocks, pools, clock, clubs);
        build_officials(&candidates, |person_at| {
            let Ok(start) = usize::try_from(person_at) else {
                return Ok(None);
            };
            Ok(decoder
                .decode_at_start(game_db, start)?
                .map(|person| person.name))
        })?
    };
    counts.without_person = without_person;
    counts.contested_ids = contested;
    let walk_ms = started.elapsed().as_secs_f64() * 1000.0;
    let table = OfficialsTable {
        officials,
        counts,
        section_ms,
        walk_ms,
    };
    Ok(TableRead {
        rows: table.json_lines(),
        summary: table.summary(),
    })
}

/// Read the officials of a save from its container, without a shared session.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_from(&ReadSession::with_rules(container, info, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clubs::ClubIndex;
    use crate::scan::{NamePools, locate_name_pools};

    const CLOCK: Date = Date {
        year: 2026,
        month: 7,
        day: 1,
    };

    fn layout() -> &'static MatchSummaryLayout {
        &fm27::MATCH_SUMMARIES
    }

    /// A packed date: the day of the year and the year, so a row's date decodes.
    fn date_words(day_of_year: u16, year: u16) -> [u8; 4] {
        let mut bytes = [0u8; 4];
        bytes[..2].copy_from_slice(&day_of_year.to_le_bytes());
        bytes[2..].copy_from_slice(&year.to_le_bytes());
        bytes
    }

    /// The fm27 name pools holding one first name and one surname, so a block can name itself.
    fn pools_prefix() -> Vec<u8> {
        let layout = &fm27::NAME_POOLS;
        let mut buf = Vec::new();
        buf.extend_from_slice(layout.signature);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&4u32.to_le_bytes());
        buf.extend_from_slice(b"John");
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&5u32.to_le_bytes());
        buf.extend_from_slice(b"Smith");
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf
    }

    /// The pool index of a synthetic section, as the scan locates it.
    fn name_pools(buf: &[u8]) -> NamePools {
        locate_name_pools(buf, &fm27::NAME_POOLS).expect("the fixture's name pools")
    }

    /// A person block whose framed start is `start`, naming "John Smith".
    ///
    /// The fields are laid out from the layout's offsets: the name block eight bytes in front of
    /// the start, the legal-name length word right after it, the birth word, then the seven zero
    /// bytes and the personality run the marker is.
    fn write_person_block(buf: &mut [u8], start: usize) {
        let layout = &fm27::PERSON_BLOCKS;
        let name_block = start - 8;
        buf[name_block..start].fill(0); // trait bits
        buf[start..start + 4].copy_from_slice(&0u32.to_le_bytes()); // first name
        buf[start + 4] = 0;
        buf[start + 5..start + 9].copy_from_slice(&0u32.to_le_bytes()); // surname
        buf[start + 9] = 0;
        buf[start + 10..start + 14].copy_from_slice(&MISSING_REFERENCE.to_le_bytes());
        buf[start + 14] = 0;
        buf[start + 15..start + 19].copy_from_slice(&0u32.to_le_bytes()); // no legal name
        let birth = start + layout.legal_name_offset_from_block_start as usize;
        buf[birth..birth + 4].copy_from_slice(&date_words(180, 1990));
        let zero_run = birth + layout.date_zero_bytes_offset_from_birth as usize;
        for index in 0..layout.date_zero_bytes_count as usize {
            buf[zero_run + index] = 0;
        }
        let zero_at = birth + layout.personality_offset_from_birth as usize - 1;
        assert_eq!(
            buf[zero_at], 0,
            "the marker's zero byte sits in the zero run"
        );
        for index in 0..layout.personality_count as usize {
            buf[zero_at + 1 + index] = 10;
        }
        // No relations: the present byte is zero.
        let present = birth + layout.relation_present_offset_from_birth as usize;
        buf[present] = 0;
    }

    /// One summary object: a sound header naming `index` and `uid`, `rows` match rows, two empty
    /// trailing arrays and a valid closing date.
    fn object(index: u32, uid: u32, rows: u8) -> Vec<u8> {
        let layout = layout();
        let mut buf = vec![0u8; layout.header_bytes as usize];
        buf[layout.official_index_offset as usize..][..4].copy_from_slice(&index.to_le_bytes());
        buf[layout.uid_offset as usize..][..4].copy_from_slice(&uid.to_le_bytes());
        buf[layout.uid_copy_offset as usize..][..4].copy_from_slice(&uid.to_le_bytes());
        buf[layout.kind_offset as usize] = layout.kind_value as u8;
        buf[layout.header_word_offset as usize..][..4].copy_from_slice(&0u32.to_le_bytes());
        for offset in layout.ability_offsets {
            buf[*offset as usize] = 100;
        }
        for offset in 0..layout.attributes_count {
            buf[(layout.attributes_offset + offset) as usize] = 10;
        }
        for offset in layout.flag_offsets {
            buf[*offset as usize] = 0;
        }
        buf[layout.count_offset as usize] = rows;
        for row in 0..rows {
            let at = buf.len();
            buf.resize(at + layout.record_bytes as usize, 0);
            buf[at + layout.lead_byte_offset as usize] = layout.lead_byte_value as u8;
            let date = date_words(100 + u16::from(row), 2026);
            buf[at + layout.date_offset as usize..][..4].copy_from_slice(&date);
            buf[at + layout.competition_id_offset as usize..][..4]
                .copy_from_slice(&11u32.to_le_bytes());
            buf[at + layout.home_team_id_offset as usize..][..4]
                .copy_from_slice(&(100u32 + u32::from(row)).to_le_bytes());
            buf[at + layout.away_team_id_offset as usize..][..4]
                .copy_from_slice(&(200u32 + u32::from(row)).to_le_bytes());
        }
        for _ in 0..layout.trailing_array_count {
            buf.extend_from_slice(&0u32.to_le_bytes());
        }
        buf.extend_from_slice(&date_words(100, 2026));
        buf
    }

    /// A section: the name pools, then each object followed by the person block a row needs.
    fn section(objects: &[(u32, u32, u8)]) -> Vec<u8> {
        let mut buf = pools_prefix();
        buf.resize(buf.len() + 64, 0);
        for &(index, uid, rows) in objects {
            let written = object(index, uid, rows);
            let close_at = buf.len() + written.len() - 4;
            buf.extend_from_slice(&written);
            // The person block sits one byte past the object's end, as the layout says. Its name
            // block lies eight bytes in front of that start, over the object's closing date, so
            // the date is written back last: the two records share those bytes.
            buf.push(0);
            let start = buf.len();
            buf.resize(start + 96, 0);
            write_person_block(&mut buf, start);
            buf[close_at..close_at + 4].copy_from_slice(&date_words(100, 2026));
        }
        buf
    }

    /// Read the whole fixture as the reader does: walk, then decode the blocks.
    fn read(game_db: &[u8]) -> (Vec<Official>, OfficialsCounts) {
        let walk = SummaryWalk::new(layout());
        let (found, mut counts) = candidates(game_db, &walk);
        if found.is_empty() {
            return (Vec::new(), counts);
        }
        let pools = name_pools(game_db);
        let clubs = ClubIndex::for_tests(Vec::new());
        let decoder = PersonDecoder::new(&fm27::PERSON_BLOCKS, &pools, CLOCK, &clubs);
        let (officials, without_person, contested) = build_officials(&found, |person_at| {
            let start = usize::try_from(person_at).expect("a forward offset");
            Ok(decoder
                .decode_at_start(game_db, start)?
                .map(|person| person.name))
        })
        .expect("an officials decode");
        counts.without_person = without_person;
        counts.contested_ids = contested;
        (officials, counts)
    }

    /// Where an object's person block begins, for a section that holds one object.
    fn first_person_at(game_db: &[u8]) -> i64 {
        let walk = SummaryWalk::new(layout());
        let (found, _) = candidates(game_db, &walk);
        found[0].person_at
    }

    #[test]
    fn an_object_names_one_official_and_the_rows_come_out_in_id_order() {
        // The stored index is the reference id less one, so index 6 is referee 7.
        let game_db = section(&[(6, 500, 1), (2, 400, 2)]);
        let (officials, counts) = read(&game_db);
        let ids: Vec<u32> = officials
            .iter()
            .map(|official| official.referee_id)
            .collect();
        assert_eq!(ids, vec![3, 7]);
        assert_eq!(officials[0].person_uid, 400);
        assert_eq!(officials[0].name.as_deref(), Some("John Smith"));
        assert_eq!(counts.objects, 2);
        assert_eq!(counts.objects_complete, 2);
        assert_eq!(counts.objects_with_official, 2);
        assert_eq!(counts.without_person, 0);
    }

    #[test]
    fn the_stored_index_is_the_reference_less_one_and_the_missing_word_names_nobody() {
        // 0xFFFFFFFD is the last index that can still be a reference: one more than that is the
        // missing reference itself, which names nobody.
        let game_db = section(&[(0xFFFF_FFFD, 500, 0), (0xFFFF_FFFE, 600, 0)]);
        let (officials, counts) = read(&game_db);
        assert_eq!(officials.len(), 1);
        assert_eq!(officials[0].referee_id, 0xFFFF_FFFE);
        assert_eq!(counts.objects, 2);
        assert_eq!(counts.objects_with_official, 1);
        // The object that names nobody never asks for a person block.
        assert_eq!(counts.without_person, 0);
    }

    #[test]
    fn two_officials_with_one_id_are_one_row_while_they_agree_and_none_when_they_do_not() {
        // The same index and uid twice: the row survives, once.
        let game_db = section(&[(4, 500, 1), (4, 500, 1)]);
        let (officials, counts) = read(&game_db);
        assert_eq!(officials.len(), 1);
        assert_eq!(officials[0].referee_id, 5);
        assert_eq!(counts.contested_ids, 0);
        // A different uid under the same index is a contest: the id is dropped whole.
        let game_db = section(&[(4, 500, 1), (4, 700, 1)]);
        let (officials, counts) = read(&game_db);
        assert!(officials.is_empty());
        assert_eq!(counts.contested_ids, 1);
    }

    #[test]
    fn an_object_whose_person_block_does_not_validate_contributes_nothing() {
        // One object whose person block cannot be one: the other object's row survives.
        let mut game_db = section(&[(2, 400, 1), (6, 500, 1)]);
        let block = first_person_at(&game_db) as usize;
        game_db[block..block + 96].fill(0);
        let (officials, counts) = read(&game_db);
        let ids: Vec<u32> = officials
            .iter()
            .map(|official| official.referee_id)
            .collect();
        assert_eq!(ids, vec![7]);
        assert_eq!(counts.without_person, 1);
    }

    #[test]
    fn an_object_that_does_not_close_is_counted_but_names_nobody() {
        // A row count of two where the object holds one row: no object, so no official.
        let mut game_db = section(&[(6, 500, 1)]);
        let first_object = pools_prefix().len() + 64;
        game_db[first_object + layout().count_offset as usize] = 2;
        let (officials, counts) = read(&game_db);
        assert!(officials.is_empty());
        assert_eq!(counts.objects, 1);
        assert_eq!(counts.objects_complete, 0);
    }

    #[test]
    fn a_person_block_framed_elsewhere_is_not_this_officials() {
        // The block validates, but not from the start the caller framed: one byte of the name
        // block moved means the block begins elsewhere, and a block that begins elsewhere is a
        // different record.
        let mut game_db = section(&[(6, 500, 1)]);
        let block = first_person_at(&game_db) as usize;
        let pools = name_pools(&game_db);
        let clubs = ClubIndex::for_tests(Vec::new());
        let decoder = PersonDecoder::new(&fm27::PERSON_BLOCKS, &pools, CLOCK, &clubs);
        assert!(decoder.decode_at_start(&game_db, block).unwrap().is_some());
        game_db[block + 4] = 1; // the first name id's required zero byte
        assert!(decoder.decode_at_start(&game_db, block).unwrap().is_none());
    }

    #[test]
    fn json_carries_the_models_three_keys_in_order() {
        let official = Official {
            referee_id: 12,
            person_uid: 7001,
            name: Some("João Silva".to_string()),
        };
        assert_eq!(
            official.json_line(),
            r#"{"referee_id":12,"person_uid":7001,"name":"João Silva"}"#
        );
        let unnamed = Official {
            referee_id: 12,
            person_uid: 7001,
            name: None,
        };
        assert_eq!(
            unnamed.json_line(),
            r#"{"referee_id":12,"person_uid":7001,"name":null}"#
        );
    }

    fn info(known_build: bool, build: &str) -> SaveInfo {
        SaveInfo {
            game: "FM27".to_string(),
            build: build.to_string(),
            build_number: 0,
            known_build,
            db_version: "27.0.0".to_string(),
            game_date: Some(CLOCK),
            time_slot: 0,
            section_schemas: Vec::new(),
        }
    }

    #[test]
    fn a_build_with_no_registered_layout_reports_no_rows_and_no_error() {
        let live = info(false, "27.0.0+2493426");
        assert!(supported_layouts(&live).is_none());
        let read = unsupported_read(&live);
        assert!(read.rows.is_empty());
        assert!(
            read.summary
                .contains("not registered for FM27 build 27.0.0+2493426"),
            "{}",
            read.summary
        );
        assert!(
            read.summary.contains("UnsupportedGameError"),
            "{}",
            read.summary
        );
        // The registered build of each edition is read; no other build is.
        assert!(supported_layouts(&info(true, "27.0.0+2486695")).is_some());
        let mut fm26 = info(true, "26.3.2+2329565");
        fm26.game = "FM26".to_string();
        assert!(supported_layouts(&fm26).is_some());
    }
}
