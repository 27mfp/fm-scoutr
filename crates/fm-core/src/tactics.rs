//! The `tactics`, `set-pieces` and `selections` tables: the manager's own teams, team by team.
//!
//! Ported from `fmsave`'s `_save.py::_decode_tactics_tables`,
//! `readers/tactics.py` and `models/tactics.py`, quirks included.
//!
//! **All three tables come out of one walk** over `tactics_man`, and the walk covers the teams
//! of the club the save's human manager runs and nothing else. Most of the section is a store
//! of line-ups for other clubs, which is never walked. A save whose manager runs no club reads
//! all three tables empty: that is a save with nothing here to decode, not a failure, and the
//! section is still opened first so a damaged section is an error either way.
//!
//! **A team block is found by its team id**, followed by the layout's block marker, and only
//! where those six bytes appear exactly once: a second match means the offset the walk would
//! start from is a guess. A block **ends where the next stored block begins**, whichever team
//! that is, and the stored blocks are found by structure instead — every marker hit is tried as
//! the end of a team id and kept when the selection part after it parses. That is what bounds
//! the manager's national teams, which no club record lists. Not every team of the club has a
//! block, and a team with none has no rows at all.
//!
//! **A tactic record is bounded by the next signature, never by the walk.** The count in front
//! of the records says how many to look for, and the bytes after a record's last slot block are
//! not decoded at all, so a record whose slot walk breaks costs its own slots and nothing else.
//! When the listed signatures fall short of that count, the block is retried once with unlisted
//! signature variants read as records too, and the retry is kept only when it reads exactly the
//! claimed records, each one whole, with its out-of-possession index bytes a permutation of the
//! slot numbers. Only on the retry may a setting unit's separator byte hold any value, which is
//! what lets a variant's record decode: what still binds is that the record walks whole and that
//! its index bytes permute, so a coincidental lead match inside a real record — which almost
//! always reads as an unlisted signature — still cuts that record's walk short and is refused.
//!
//! **The slots are pairs, not two runs of eleven.** A record holds the in-possession block and
//! then its out-of-possession block, which is the one carrying the extra index byte. Walked as
//! two runs of eleven the walk stops at the third block on every record measured. FM27 stores
//! twelve undecoded bytes between the pair, skipped only on an exact landing on a slot tag inside
//! the same record; FM26 stores none, and its layout says so.
//!
//! **A set-piece routine is decoded backwards**, by its stored length: the shortest length whose
//! length word sits exactly that many bytes in front of the routine's tail wins, and the tail is
//! a flag byte in a two-byte range and four code bytes in a wide range rather than a constant.
//! An empty slot stores a length of zero, which is a routine with no name and not a failure. The
//! routines come from their own area, which is searched for its marker and accepted only when
//! every default run and counted group walks completely. The first partial walk is kept for what
//! it says about where the area is — a marker alone can occur in a tactic's setting bits — and
//! counted as incomplete; its position still bounds a block's records, so trailing library
//! records cannot fill a record a team block claims.
//!
//! # What the rows say, and what they deliberately do not
//!
//! The rows are dense and mostly unlabelled: a mentality code carries the word the game showed
//! for the seven codes a manager's tactics screen confirmed, eleven position bits carry the
//! label a tactics screen showed for them and every other bit reads `unknown` with its bit
//! number kept, roles and the 19 team-instruction bytes have no label at all, and a setting unit
//! ships its two bit fields and head byte as the raw numbers they are. Labels that are not there
//! are not invented here either.
//!
//! # What this reader does not carry over
//!
//! The reference keeps a set of anomaly counters for its validation report and gates each
//! reader's result on them: a failed tactic or set-piece gate leaves no table behind, a failed
//! selection gate stops only `selections`. Those gates are warnings on a save opened non-strict,
//! which is how `fm` and the import read a save, and the counters behind them are pure reporting
//! — except the two that decide a row, which are kept: whether a record's slot walk completed
//! and whether its index bytes are a permutation. Everything this reader does keep is counted
//! for the summaries. Neither registered edition reaches the reference's two
//! `UnsupportedGameError` paths (records and named routines are supported by both), so those are
//! not reproduced.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, find_bytes, slice, starts_with, u16_at, u32_at};
use crate::clubs::ClubIndex;
use crate::container::{Error, Result};
use crate::info::SaveInfo;
use crate::json::{self, JsonObject};
use crate::layouts::{TacticsLayout, fm26, fm27};
use crate::players::PlayerTable;
use crate::scan::{MISSING_REFERENCE, PlayerRecords};
use crate::tables::TableRead;

/// The section the manager's team blocks live in.
const SECTION: &str = "tactics_man";
/// The bytes of a stored word.
const WORD_BYTES: i64 = 4;
/// How many leading bytes the tactic signatures share before the bytes that tell their
/// variants apart, which is how a record under an unlisted variant is found.
const SIGNATURE_LEAD_BYTES: usize = 4;

/// One 24-byte setting unit of a tactic slot, as two bit fields.
///
/// A slot holds between none and about twenty of these, and they are most likely the player
/// instructions of that position, but the save stores no name for either field, so both ship as
/// the numbers they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TacticSettingUnit {
    /// The byte after the unit's lead bytes, 0 on most units and 2 or 10 on the rest.
    pub head_byte: u8,
    /// The unit's seven-byte bit field as one little-endian int.
    pub first_bits: u64,
    /// Bits 0 to 31 of the unit's twelve-byte bit field.
    pub second_bits_low: u32,
    /// Bits 32 to 63 of that field.
    pub second_bits_middle: u32,
    /// Bits 64 to 95 of that field, which is wider than 64 bits and so ships as three words.
    pub second_bits_high: u32,
}

impl TacticSettingUnit {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `TacticSettingUnit`.
    fn push_json(&self, out: &mut String) {
        json::object(out, |out| {
            out.number("head_byte", u64::from(self.head_byte));
            out.number("first_bits", self.first_bits);
            out.number("second_bits_low", u64::from(self.second_bits_low));
            out.number("second_bits_middle", u64::from(self.second_bits_middle));
            out.number("second_bits_high", u64::from(self.second_bits_high));
        });
    }
}

/// The bit fields a slot carries besides its units, and the index byte of its
/// out-of-possession block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotUnknown {
    /// Exactly one bit is set, and two slots the game shows with different roles can store the
    /// same bits, so they are not the role on their own.
    pub in_possession_role_bits: u64,
    pub in_possession_trail_bits: u64,
    pub out_of_possession_role_bits: u64,
    pub out_of_possession_trail_bits: u64,
    /// A permutation of the slot numbers on almost every record measured.
    pub out_of_possession_position_index: Option<u8>,
}

/// One position of a tactic, in possession and out of possession.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TacticSlot {
    /// The slot's place in the tactic, 0 for the first.
    pub number: u32,
    /// The bit numbers the in-possession mask sets, in ascending order, column flags left out.
    pub in_possession_positions: Vec<u8>,
    /// The whole in-possession mask, column flags included.
    pub in_possession_mask: u32,
    pub in_possession_setting_count: u32,
    pub in_possession_settings: Vec<TacticSettingUnit>,
    pub out_of_possession_positions: Vec<u8>,
    pub out_of_possession_mask: u32,
    pub out_of_possession_setting_count: u32,
    pub out_of_possession_settings: Vec<TacticSettingUnit>,
    pub unknown: SlotUnknown,
}

impl TacticSlot {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `TacticSlot`.
    fn push_json(&self, out: &mut String) {
        json::object(out, |out| {
            out.number("number", u64::from(self.number));
            push_positions(
                out,
                "in_possession_positions",
                &self.in_possession_positions,
            );
            out.number("in_possession_mask", u64::from(self.in_possession_mask));
            out.number(
                "in_possession_setting_count",
                u64::from(self.in_possession_setting_count),
            );
            out.array(
                "in_possession_settings",
                self.in_possession_settings.iter(),
                |out, unit| unit.push_json(out),
            );
            push_positions(
                out,
                "out_of_possession_positions",
                &self.out_of_possession_positions,
            );
            out.number(
                "out_of_possession_mask",
                u64::from(self.out_of_possession_mask),
            );
            out.number(
                "out_of_possession_setting_count",
                u64::from(self.out_of_possession_setting_count),
            );
            out.array(
                "out_of_possession_settings",
                self.out_of_possession_settings.iter(),
                |out, unit| unit.push_json(out),
            );
            out.object("unknown", |out| {
                out.number(
                    "in_possession_role_bits",
                    self.unknown.in_possession_role_bits,
                );
                out.number(
                    "in_possession_trail_bits",
                    self.unknown.in_possession_trail_bits,
                );
                out.number(
                    "out_of_possession_role_bits",
                    self.unknown.out_of_possession_role_bits,
                );
                out.number(
                    "out_of_possession_trail_bits",
                    self.unknown.out_of_possession_trail_bits,
                );
                if let Some(index) = self.unknown.out_of_possession_position_index {
                    out.number("out_of_possession_position_index", u64::from(index));
                }
            });
        });
    }
}

/// The labels of a coded list and the codes they were read from, which is what
/// `record_to_dict` gives one tuple of coded values.
fn push_positions(out: &mut JsonObject<'_>, name: &str, positions: &[u8]) {
    out.array(name, positions.iter().copied(), |out, bit| {
        json::push_json_string(out, position_label(bit));
    });
    out.array(
        &format!("{name}_code"),
        positions.iter().copied(),
        |out, bit| {
            out.push_str(&bit.to_string());
        },
    );
}

/// The label an FM27 tactics screen showed for a position bit, or `unknown`.
///
/// Eleven bits carry a label; bits 1, 5, 6 and 10 appear in stored formations but on no screen
/// compared, so they read unknown with their bit number kept.
pub fn position_label(bit: u8) -> &'static str {
    match bit {
        0 => "goalkeeper",
        2 => "defender_right",
        3 => "defender_left",
        4 => "defender_centre",
        7 => "defensive_midfielder",
        8 => "midfielder_right",
        9 => "midfielder_left",
        11 => "attacking_midfielder_right",
        12 => "attacking_midfielder_left",
        13 => "attacking_midfielder_centre",
        14 => "striker_centre",
        _ => "unknown",
    }
}

/// The word the game shows for a mentality code, or `unknown` for any other code.
pub fn mentality_label(code: u8) -> &'static str {
    match code {
        1 => "very_defensive",
        2 => "defensive",
        3 => "cautious",
        4 => "balanced",
        5 => "positive",
        6 => "attacking",
        7 => "very_attacking",
        _ => "unknown",
    }
}

/// One stored copy of one tactic, belonging to one team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tactic {
    /// The club the team plays for; None for a team no club lists.
    pub club_uid: Option<u32>,
    pub club_name: Option<String>,
    pub team_id: u32,
    /// The team's place in that club's own team list, 0 for its first team.
    pub team_slot: Option<u32>,
    /// The copy's place among the team's own tactics. Nothing stored says which is selected.
    pub index: u32,
    pub name: String,
    pub style_name: String,
    /// The stored mentality code, which [`mentality_label`] names.
    pub mentality: u8,
    pub slots: Vec<TacticSlot>,
    /// The 19 team-instruction bytes; byte 2 is the mentality.
    pub team_instructions: Vec<u8>,
    pub style_code: u32,
}

impl Tactic {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Tactic`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(2048 + self.slots.len() * 512);
        json::object(&mut out, |out| {
            out.optional_number("club_uid", self.club_uid.map(u64::from));
            out.optional_text("club_name", self.club_name.as_deref());
            out.number("team_id", u64::from(self.team_id));
            out.optional_number("team_slot", self.team_slot.map(u64::from));
            out.number("index", u64::from(self.index));
            out.text("name", &self.name);
            out.text("style_name", &self.style_name);
            out.text("mentality", mentality_label(self.mentality));
            out.number("mentality_code", u64::from(self.mentality));
            out.array("slots", self.slots.iter(), |out, slot| slot.push_json(out));
            out.object("unknown", |out| {
                for (position, value) in self.team_instructions.iter().enumerate() {
                    out.number(
                        &format!("team_instruction_{position:02}"),
                        u64::from(*value),
                    );
                }
                out.number("style_code", u64::from(self.style_code));
            });
        });
        out
    }
}

/// One set-piece routine slot of one team, named or unnamed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetPieceRoutine {
    pub club_uid: Option<u32>,
    pub club_name: Option<String>,
    pub team_id: u32,
    pub team_slot: Option<u32>,
    /// The routine's place in the team's stored routines; which situation it is for is not
    /// stored as text.
    pub slot: u32,
    /// The stored name, or None when the slot holds no name.
    pub name: Option<String>,
}

impl SetPieceRoutine {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `SetPieceRoutine`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(128);
        json::object(&mut out, |out| {
            out.optional_number("club_uid", self.club_uid.map(u64::from));
            out.optional_text("club_name", self.club_name.as_deref());
            out.number("team_id", u64::from(self.team_id));
            out.optional_number("team_slot", self.team_slot.map(u64::from));
            out.number("slot", u64::from(self.slot));
            out.optional_text("name", self.name.as_deref());
        });
        out
    }
}

/// One player picked in one team's stored selection: a starter or a substitute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub club_uid: Option<u32>,
    pub club_name: Option<String>,
    pub team_id: u32,
    pub team_slot: Option<u32>,
    pub substitute: bool,
    /// The place within the starters or within the substitutes. A starter's is the tactic slot
    /// it fills, in the tactic the team has selected.
    pub slot: i64,
    /// The picked player, or None when the stored pick names no player record.
    pub player_uid: Option<u32>,
    pub player_name: Option<String>,
}

impl Selection {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Selection`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(160);
        json::object(&mut out, |out| {
            out.optional_number("club_uid", self.club_uid.map(u64::from));
            out.optional_text("club_name", self.club_name.as_deref());
            out.number("team_id", u64::from(self.team_id));
            out.optional_number("team_slot", self.team_slot.map(u64::from));
            out.boolean("substitute", self.substitute);
            out.signed("slot", self.slot);
            out.optional_number("player_uid", self.player_uid.map(u64::from));
            out.optional_text("player_name", self.player_name.as_deref());
        });
        out
    }
}

/// What the walk and the build counted, besides the rows themselves.
///
/// These are the reference's counts, minus the ones that only describe an anomaly to its
/// validation report (the unlisted-signature byte census and the unexpected-separator tallies).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TacticStats {
    pub club_team_count: u32,
    pub header_blocks: u32,
    pub stored_blocks: u32,
    pub stored_club_blocks: u32,
    pub blocks_found: u32,
    /// Blocks whose stored count claims a tactic record.
    pub tactic_blocks: u32,
    /// Those where every claimed record was found.
    pub tactic_blocks_count_matching: u32,
    pub empty_tactic_blocks: u32,
    /// Empty blocks whose stored count was nonzero but overridden by the no-tactics value.
    pub flagged_tactic_counts: u32,
    pub missing_tactics: u32,
    pub preset_tactics: u32,
    /// Unlisted-signature records the lenient retry read into a block's list.
    pub unlisted_records_read: u32,
    /// Tactic rows whose slot walk stopped early.
    pub slot_walks_incomplete: u32,
    /// Tactic rows whose index bytes are not a permutation of the slot numbers.
    pub index_permutations_missing: u32,
    pub routine_blocks: u32,
    /// Blocks whose default runs and counted groups were all read.
    pub routine_blocks_complete: u32,
    pub routines: u32,
    pub named_routines: u32,
    /// Every selector of every block's selection part, one of the picks included.
    pub selectors: u32,
    /// Those a player record claimed.
    pub selectors_resolved: u32,
    /// Those whose player plays for the managed club.
    pub selectors_at_club: u32,
    pub picks: u32,
    pub picks_resolved: u32,
    pub picks_at_club: u32,
}

/// The three tables of one walk, and what the walk cost.
pub struct TacticsTables {
    pub tactics: Vec<Tactic>,
    pub set_pieces: Vec<SetPieceRoutine>,
    pub selections: Vec<Selection>,
    pub stats: TacticStats,
    /// Whether the save's human manager runs a club at all.
    pub managed_club: bool,
    pub section_ms: f64,
    pub walk_ms: f64,
    pub build_ms: f64,
}

impl TacticsTables {
    fn empty(section_ms: f64) -> Self {
        Self {
            tactics: Vec::new(),
            set_pieces: Vec::new(),
            selections: Vec::new(),
            stats: TacticStats::default(),
            managed_club: false,
            section_ms,
            walk_ms: 0.0,
            build_ms: 0.0,
        }
    }

    fn total_ms(&self) -> f64 {
        self.section_ms + self.walk_ms + self.build_ms
    }

    /// The line `fm` prints for the table a save with no managed club has none of.
    fn no_managed_club(&self, what: &str) -> String {
        format!(
            "0 {what}: the save's human manager runs no club, so no team block of one is stored \
             (tactics_man section {:.1} ms)",
            self.section_ms,
        )
    }

    /// Every tactic row's JSON line, in stored team and tactic order.
    pub fn tactics_json_lines(&self) -> Vec<String> {
        self.tactics.iter().map(Tactic::json_line).collect()
    }

    /// Every set-piece routine row's JSON line, team by team and slot by slot.
    pub fn set_pieces_json_lines(&self) -> Vec<String> {
        self.set_pieces
            .iter()
            .map(SetPieceRoutine::json_line)
            .collect()
    }

    /// Every selection row's JSON line: starters first, then substitutes, by team.
    pub fn selections_json_lines(&self) -> Vec<String> {
        self.selections.iter().map(Selection::json_line).collect()
    }

    /// The one-line report `fm` prints for `tactics`.
    pub fn tactics_summary(&self) -> String {
        if !self.managed_club {
            return self.no_managed_club("tactics");
        }
        let stats = &self.stats;
        format!(
            "{} tactics over {} team blocks ({} of the club's {} teams with a block; {} blocks \
             claim {} records, {} read whole, {} missing, {} from an unlisted signature; {} slot \
             walks short) in {:.1} ms: walk {:.1} ms, build {:.1} ms (tactics_man section {:.1} ms)",
            self.tactics.len(),
            stats.blocks_found,
            stats.blocks_found,
            stats.club_team_count,
            stats.tactic_blocks,
            stats.tactic_blocks + stats.empty_tactic_blocks,
            stats.tactic_blocks_count_matching,
            stats.missing_tactics,
            stats.unlisted_records_read,
            stats.slot_walks_incomplete,
            self.total_ms(),
            self.walk_ms,
            self.build_ms,
            self.section_ms,
        )
    }

    /// The one-line report `fm` prints for `set-pieces`.
    pub fn set_pieces_summary(&self) -> String {
        if !self.managed_club {
            return self.no_managed_club("set-piece routines");
        }
        let stats = &self.stats;
        format!(
            "{} set-piece routines ({} named) in {} of {} blocks walked whole, over {} team \
             blocks, in {:.1} ms: walk {:.1} ms, build {:.1} ms (tactics_man section {:.1} ms)",
            self.set_pieces.len(),
            stats.named_routines,
            stats.routine_blocks_complete,
            stats.routine_blocks,
            stats.blocks_found,
            self.total_ms(),
            self.walk_ms,
            self.build_ms,
            self.section_ms,
        )
    }

    /// The one-line report `fm` prints for `selections`.
    pub fn selections_summary(&self) -> String {
        if !self.managed_club {
            return self.no_managed_club("selections");
        }
        let substitutes = self.selections.iter().filter(|row| row.substitute).count();
        let stats = &self.stats;
        format!(
            "{} selections ({} starters, {substitutes} substitutes; {} picks resolved, {} at the \
             managed club) over {} team blocks in {:.1} ms: walk {:.1} ms, build {:.1} ms \
             (tactics_man section {:.1} ms)",
            self.selections.len(),
            self.selections.len() - substitutes,
            stats.picks_resolved,
            stats.picks_at_club,
            stats.blocks_found,
            self.total_ms(),
            self.walk_ms,
            self.build_ms,
            self.section_ms,
        )
    }
}

/// The tactics layout of a game edition, or None for an edition this reader does not carry.
/// Both editions register one.
pub fn tactics_layout(major: u16) -> Option<&'static TacticsLayout> {
    match major {
        26 => Some(&fm26::TACTICS),
        27 => Some(&fm27::TACTICS),
        _ => None,
    }
}

/// The tactics layout of the save's game, or the error `fm` reports when it carries none.
pub fn tactics_layout_for(info: &SaveInfo) -> Result<&'static TacticsLayout> {
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(tactics_layout)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no tactics layout for",
                info.game
            ))
        })
}

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("{SECTION}: {message}"))
}

fn too_short(what: &str) -> Error {
    layout_mismatch(format!("the section ends inside {what}"))
}

/// A little-endian unsigned int of `length` bytes, as `int.from_bytes(..., "little")` reads it.
fn int_from(buf: &[u8], at: i64, length: i64) -> Option<u64> {
    let bytes = slice(buf, at, at + length)?;
    let mut value = 0u64;
    for (step, &byte) in bytes.iter().enumerate() {
        if step >= 8 {
            break;
        }
        value |= u64::from(byte) << (8 * step as u32);
    }
    Some(value)
}

/// One length-prefixed UTF-8 string and the offset just past it, within `limit`.
fn read_text(
    section: &[u8],
    cursor: i64,
    limit: i64,
    layout: &TacticsLayout,
    what: &str,
) -> Result<(String, i64)> {
    let (lowest_length, highest_length) = layout.name_length_range;
    if cursor + WORD_BYTES > limit {
        return Err(too_short(&format!("the length of {what}")));
    }
    let length = i64::from(
        u32_at(section, cursor).ok_or_else(|| too_short(&format!("the length of {what}")))?,
    );
    let text_at = cursor + WORD_BYTES;
    if !(lowest_length..=highest_length).contains(&length) {
        return Err(layout_mismatch(format!(
            "{what} claims {length} bytes, outside the {lowest_length} to {highest_length} \
             fmsave expects"
        )));
    }
    if text_at + length > limit {
        return Err(too_short(what));
    }
    let bytes = slice(section, text_at, text_at + length).ok_or_else(|| too_short(what))?;
    let text = std::str::from_utf8(bytes)
        .map_err(|_| layout_mismatch(format!("{what} is not valid UTF-8")))?;
    Ok((text.to_owned(), text_at + length))
}

/// One stored byte at a cursor the caller has already bounds-checked.
fn expect_byte(section: &[u8], cursor: i64, expected: i64, what: &str) -> Result<i64> {
    if byte_at(section, cursor).map(i64::from) != Some(expected) {
        return Err(layout_mismatch(format!(
            "{what} is not where fmsave expects it"
        )));
    }
    Ok(cursor + 1)
}

/// Every byte of `expected` at `cursor`, and the offset just past them.
fn expect_bytes(section: &[u8], cursor: i64, expected: &[u8], what: &str) -> Result<i64> {
    if !starts_with(section, expected, cursor) {
        return Err(layout_mismatch(format!(
            "{what} is not where fmsave expects it"
        )));
    }
    Ok(cursor + expected.len() as i64)
}

/// One selector list and the offset just past it.
///
/// Nothing caps the count but the bytes left in the block: one list of 99 selectors exists on
/// the saves measured, so a fixed cap would have to be wider than any shape check it gives.
fn read_selector_list(
    section: &[u8],
    cursor: i64,
    limit: i64,
    layout: &TacticsLayout,
    what: &str,
) -> Result<(Vec<u32>, i64)> {
    if cursor + WORD_BYTES > limit {
        return Err(too_short(&format!("the count of {what}")));
    }
    let count = i64::from(
        u32_at(section, cursor).ok_or_else(|| too_short(&format!("the count of {what}")))?,
    );
    let mut cursor = cursor + WORD_BYTES;
    // The lead byte and the selector of one entry.
    let item_bytes = 1 + WORD_BYTES;
    if count > (limit - cursor) / item_bytes {
        return Err(layout_mismatch(format!(
            "{what} claims {count} entries and the section ends first"
        )));
    }
    let mut selectors = Vec::with_capacity(count as usize);
    for _ in 0..count {
        cursor = expect_byte(
            section,
            cursor,
            layout.list_item_lead_byte,
            &format!("an entry of {what}"),
        )?;
        selectors.push(
            u32_at(section, cursor).ok_or_else(|| too_short(&format!("an entry of {what}")))?,
        );
        cursor += WORD_BYTES;
    }
    Ok((selectors, cursor))
}

/// One team block's selection part: its selectors, its stored places and its tactic count.
struct SelectionPart {
    /// Every selector the part stores, the empty ones left out.
    selectors: Vec<u32>,
    /// The starter and substitute places exactly as stored, empty places included.
    slots: Vec<u32>,
    /// How many tactic records the block claims; 0 for a block carrying the no-tactics value.
    tactic_count: i64,
    /// Where the part ends, which is where its records are searched from.
    end: i64,
    /// Whether the no-tactics value overrode a nonzero stored count.
    count_flagged: bool,
}

/// Walk one block's selection part, which is read for its selectors and its tactic count.
///
/// The starter and substitute places ship as the selections. Who takes which set piece and how
/// the squad is ordered are out of scope: those lists are walked only to reach the tactic count.
fn read_selection_part(
    section: &[u8],
    block_start: i64,
    block_end: i64,
    layout: &TacticsLayout,
) -> Result<SelectionPart> {
    let mut cursor = expect_bytes(
        section,
        block_start + WORD_BYTES,
        layout.block_marker,
        "a team block's marker",
    )?;
    let (_label, next) = read_text(section, cursor, block_end, layout, "a selection label")?;
    cursor = next;
    let slots_start = cursor;
    let slots_bytes = layout.selection_slot_count * WORD_BYTES;
    if cursor + slots_bytes > block_end {
        return Err(too_short("a block's selection slots"));
    }
    let mut slots = Vec::with_capacity(layout.selection_slot_count as usize);
    for slot in 0..layout.selection_slot_count {
        slots.push(
            u32_at(section, slots_start + slot * WORD_BYTES)
                .ok_or_else(|| too_short("a block's selection slots"))?,
        );
    }
    let mut selectors = slots.clone();
    cursor += slots_bytes;
    cursor = expect_bytes(
        section,
        cursor,
        layout.selection_end_marker,
        "a selection's end marker",
    )?;
    for what in ["the first selector list", "the second selector list"] {
        let (list, next) = read_selector_list(section, cursor, block_end, layout, what)?;
        selectors.extend(list);
        cursor = next;
    }
    if cursor + 1 + WORD_BYTES > block_end {
        return Err(too_short("a block's single selector"));
    }
    cursor = expect_byte(
        section,
        cursor,
        layout.list_item_lead_byte,
        "a block's single selector",
    )?;
    selectors.push(u32_at(section, cursor).ok_or_else(|| too_short("a block's single selector"))?);
    cursor += WORD_BYTES;
    // The observed marker variants introduce the same counted selector lists, so only a known
    // marker is accepted.
    let mut found_marker = false;
    for marker in layout.taker_markers {
        if starts_with(section, marker, cursor) {
            cursor += marker.len() as i64;
            found_marker = true;
            break;
        }
    }
    if !found_marker {
        return Err(layout_mismatch(
            "a block's set-piece marker is not where fmsave expects it",
        ));
    }
    for _ in 0..layout.taker_list_count {
        let (list, next) =
            read_selector_list(section, cursor, block_end, layout, "a set-piece list")?;
        selectors.extend(list);
        cursor = next;
    }
    cursor = expect_bytes(
        section,
        cursor,
        layout.order_marker,
        "a block's order marker",
    )?;
    for _ in 0..layout.order_list_count {
        let (list, next) = read_selector_list(section, cursor, block_end, layout, "an order list")?;
        selectors.extend(list);
        cursor = next;
    }
    if cursor + 1 + WORD_BYTES + 2 > block_end {
        return Err(too_short("a block's tactic count"));
    }
    if byte_at(section, cursor).map(i64::from) != Some(layout.tactic_count_lead_byte) {
        return Err(layout_mismatch(
            "the byte in front of a block's tactic count is not zero as fmsave expects",
        ));
    }
    cursor += 1;
    let tactics_value =
        i64::from(u32_at(section, cursor).ok_or_else(|| too_short("a block's tactic count"))?);
    cursor += WORD_BYTES;
    let stored_count =
        i64::from(u16_at(section, cursor).ok_or_else(|| too_short("a block's tactic count"))?);
    // The word in front of the count is the layout's no-tactics value on exactly the blocks
    // whose count is zero, so it is read as the flag it is: a block that carries it holds no
    // record whatever the count says.
    let count_flagged = tactics_value == layout.no_tactics_value && stored_count != 0;
    let tactic_count = if tactics_value == layout.no_tactics_value {
        0
    } else {
        stored_count
    };
    Ok(SelectionPart {
        selectors: selectors
            .into_iter()
            .filter(|&selector| selector != MISSING_REFERENCE)
            .collect(),
        slots,
        tactic_count,
        end: cursor + 2,
        count_flagged,
    })
}

/// One setting unit's head byte and its two bit fields, the wider one as three words.
fn decode_setting_unit(unit: &[u8], layout: &TacticsLayout) -> TacticSettingUnit {
    let lead_bytes = layout.unit_lead.len();
    let first_field_at = lead_bytes + 1;
    let second_field_at = first_field_at + layout.unit_first_field_bytes as usize + 1;
    let head_byte = unit.get(lead_bytes).copied().unwrap_or(0);
    let first_bits =
        int_from(unit, first_field_at as i64, layout.unit_first_field_bytes).unwrap_or(0);
    let mut words = [0u32; 3];
    let second_end = second_field_at + layout.unit_second_field_bytes as usize;
    for (index, chunk) in unit
        .get(second_field_at..second_end.min(unit.len()))
        .unwrap_or(&[])
        .chunks(4)
        .enumerate()
    {
        if index >= words.len() {
            break;
        }
        let mut bytes = [0u8; 4];
        bytes[..chunk.len()].copy_from_slice(chunk);
        words[index] = u32::from_le_bytes(bytes);
    }
    TacticSettingUnit {
        head_byte,
        first_bits,
        second_bits_low: words[0],
        second_bits_middle: words[1],
        second_bits_high: words[2],
    }
}

/// One of the 22 slot blocks of a tactic record.
struct SlotBlock {
    mask: u32,
    setting_count: u32,
    settings: Vec<TacticSettingUnit>,
    role_bits: u64,
    trail_bits: u64,
    /// The extra per-position index byte, which only the out-of-possession block carries.
    position_index: Option<u8>,
    end: i64,
}

/// One slot block, or None when the bytes at `cursor` are not one.
///
/// `record_end` is where this record's own bytes stop, which is the next signature in the team
/// block or the block's own end: a block that would reach past it is not this record's, so the
/// walk stops instead of decoding the next record's bytes as this one's slots. `any_separator`
/// lets a setting unit store any value in its separator byte, which records under some unlisted
/// signatures do. A slot block that does not decode is not an error: it ends the record's walk.
fn read_slot_block(
    section: &[u8],
    cursor: i64,
    record_end: i64,
    layout: &TacticsLayout,
    with_index_byte: bool,
    any_separator: bool,
) -> Option<SlotBlock> {
    if !starts_with(section, layout.slot_tag, cursor) {
        return None;
    }
    let mut cursor = cursor + layout.slot_tag.len() as i64;
    let constant_bytes = layout.slot_constant.len() as i64;
    if cursor + WORD_BYTES + constant_bytes + WORD_BYTES > record_end {
        return None;
    }
    let mask = u32_at(section, cursor)?;
    cursor += WORD_BYTES;
    if !starts_with(section, layout.slot_constant, cursor) {
        return None;
    }
    cursor += constant_bytes;
    let setting_count = u32_at(section, cursor)?;
    cursor += WORD_BYTES;
    let setting_count_i = i64::from(setting_count);
    let (lowest_count, highest_count) = layout.unit_count_range;
    if !(lowest_count..=highest_count).contains(&setting_count_i) {
        return None;
    }
    let units_end = cursor + layout.role_bits_bytes + setting_count_i * layout.unit_bytes;
    let block_end = units_end + layout.trail_bytes + i64::from(with_index_byte);
    if block_end > record_end {
        return None;
    }
    let role_bits = int_from(section, cursor, layout.role_bits_bytes)?;
    cursor += layout.role_bits_bytes;
    let separator_at = layout.unit_lead.len() as i64 + 1 + layout.unit_first_field_bytes;
    let mut settings = Vec::with_capacity(setting_count as usize);
    for _ in 0..setting_count {
        if !starts_with(section, layout.unit_lead, cursor) {
            return None;
        }
        let unit = slice(section, cursor, cursor + layout.unit_bytes)?;
        let separator = *unit.get(separator_at as usize)?;
        if i64::from(separator) != layout.unit_separator && !any_separator {
            return None;
        }
        settings.push(decode_setting_unit(unit, layout));
        cursor += layout.unit_bytes;
    }
    let trail_bits = int_from(section, cursor, layout.trail_bytes)?;
    cursor += layout.trail_bytes;
    let position_index = if with_index_byte {
        let index = byte_at(section, cursor)?;
        cursor += 1;
        Some(index)
    } else {
        None
    };
    Some(SlotBlock {
        mask,
        setting_count,
        settings,
        role_bits,
        trail_bits,
        position_index,
        end: cursor,
    })
}

/// The positions a slot's mask sets, in ascending bit number, column flags left out.
fn mask_positions(mask: u32, layout: &TacticsLayout) -> Vec<u8> {
    (0..layout.position_bit_count)
        .filter(|bit| {
            // A bit the mask cannot hold is not set, rather than a shift that overflows.
            u32::try_from(*bit)
                .ok()
                .and_then(|bit| mask.checked_shr(bit))
                .is_some_and(|shifted| shifted & 1 == 1)
        })
        .map(|bit| bit as u8)
        .collect()
}

/// One slot of a tactic, from the pair of blocks that store it.
fn slot_from_pair(
    number: u32,
    in_possession: &SlotBlock,
    out_of_possession: &SlotBlock,
    layout: &TacticsLayout,
) -> TacticSlot {
    TacticSlot {
        number,
        in_possession_positions: mask_positions(in_possession.mask, layout),
        in_possession_mask: in_possession.mask,
        in_possession_setting_count: in_possession.setting_count,
        in_possession_settings: in_possession.settings.clone(),
        out_of_possession_positions: mask_positions(out_of_possession.mask, layout),
        out_of_possession_mask: out_of_possession.mask,
        out_of_possession_setting_count: out_of_possession.setting_count,
        out_of_possession_settings: out_of_possession.settings.clone(),
        unknown: SlotUnknown {
            in_possession_role_bits: in_possession.role_bits,
            in_possession_trail_bits: in_possession.trail_bits,
            out_of_possession_role_bits: out_of_possession.role_bits,
            out_of_possession_trail_bits: out_of_possession.trail_bits,
            out_of_possession_position_index: out_of_possession.position_index,
        },
    }
}

/// One tactic record as the walk read it, before any club or team is joined to it.
struct RawTactic {
    name: String,
    team_instructions: Vec<u8>,
    mentality_raw: u8,
    style_name: String,
    style_code: u32,
    slots: Vec<TacticSlot>,
    /// False when the record's slot walk stopped early, in which case `slots` holds the slots
    /// decoded before it stopped.
    walk_complete: bool,
    /// Whether the index bytes of the slots read are a permutation of the slot numbers.
    oop_index_permutation: bool,
}

/// One team block as the walk read it: its team, its tactics and its routine slots.
struct RawBlock {
    team_id: u32,
    tactics: Vec<RawTactic>,
    routine_names: Vec<Option<String>>,
    /// Every selector the block's selection part stores, the empty ones left out.
    selectors: Vec<u32>,
    /// The selection's starter and substitute places exactly as stored.
    selection_slots: Vec<u32>,
}

/// What the walk over the team blocks counted, besides what the blocks themselves hold.
#[derive(Debug, Clone, Copy, Default)]
struct WalkCounts {
    club_team_count: u32,
    header_blocks: u32,
    stored_blocks: u32,
    stored_club_blocks: u32,
    blocks_found: u32,
    tactic_blocks: u32,
    tactic_blocks_count_matching: u32,
    empty_tactic_blocks: u32,
    flagged_tactic_counts: u32,
    missing_tactics: u32,
    preset_tactics: u32,
    unlisted_records_read: u32,
    routine_blocks: u32,
    routine_blocks_complete: u32,
}

/// The human manager's selector and the number of team blocks the header claims.
///
/// The selector is read because the header is part of the block walk, and because the reference's
/// first gate compares it against the `humans` section; this reader evaluates no gate, so the
/// caller keeps only the block count.
fn read_header(section: &[u8], layout: &TacticsLayout) -> Result<(u32, u32)> {
    let length = section.len() as i64;
    if layout.first_block_offset > length {
        return Err(layout_mismatch(format!(
            "the section holds {length} bytes, too few for its {}-byte header",
            layout.first_block_offset
        )));
    }
    if byte_at(section, layout.header_marker_offset).map(i64::from) != Some(layout.header_marker) {
        return Err(layout_mismatch(
            "the header's constant byte is not where fmsave expects it",
        ));
    }
    let selector = u32_at(section, layout.selector_offset)
        .ok_or_else(|| layout_mismatch("the header's selector is not readable"))?;
    let block_count = u32_at(section, layout.block_count_offset)
        .ok_or_else(|| layout_mismatch("the header's block count is not readable"))?;
    Ok((selector, block_count))
}

/// The (offset, team id) of each team's own block, for the teams stored exactly once.
///
/// A team id the six locator bytes match nowhere, or in several places, gets no block: a second
/// match means the offset the walk would start from is a guess.
fn block_starts(section: &[u8], club_team_ids: &[u32], layout: &TacticsLayout) -> Vec<(i64, u32)> {
    let length = section.len() as i64;
    let mut starts = Vec::with_capacity(club_team_ids.len());
    for &team_id in club_team_ids {
        let mut needle = Vec::with_capacity(4 + layout.block_marker.len());
        needle.extend_from_slice(&team_id.to_le_bytes());
        needle.extend_from_slice(layout.block_marker);
        let Some(first) = find_bytes(section, &needle, 0, length) else {
            continue;
        };
        if find_bytes(section, &needle, first + 1, length).is_some() {
            continue;
        }
        starts.push((first, team_id));
    }
    starts.sort_by_key(|&(start, _)| start);
    starts
}

/// The start of every team block the section stores, in order, found by structure.
///
/// A block is a team id, the block marker and a whole selection part, so every marker hit is
/// tried as the end of a team id and kept when the selection part after it parses. This finds
/// blocks for teams no club record lists, such as the manager's national teams.
fn stored_block_starts(section: &[u8], layout: &TacticsLayout) -> Vec<i64> {
    let length = section.len() as i64;
    let mut starts = Vec::new();
    let mut from = layout.first_block_offset + WORD_BYTES;
    while let Some(marker_at) = find_bytes(section, layout.block_marker, from, length) {
        let block_start = marker_at - WORD_BYTES;
        if read_selection_part(section, block_start, length, layout).is_ok() {
            starts.push(block_start);
        }
        from = marker_at + 1;
    }
    starts
}

/// (offset, whether it is a user record) of the next tactic signature, or (None, false).
///
/// The supported signatures differ in their last byte alone, so all are searched for and the
/// earlier one wins. On a tie the preset signature is the answer, as the reference's minimum
/// over the (offset, is-user) pairs gives it.
fn next_signature(
    section: &[u8],
    search_from: i64,
    block_end: i64,
    layout: &TacticsLayout,
) -> (Option<i64>, bool) {
    let mut best: Option<(i64, bool)> = None;
    for (signature, is_user) in [
        (layout.user_signature, true),
        (layout.alternate_signature, true),
        (layout.preset_signature, false),
    ] {
        let Some(hit) = find_bytes(section, signature, search_from, block_end) else {
            continue;
        };
        best = Some(match best {
            None => (hit, is_user),
            Some((at, best_is_user)) => {
                if hit < at || (hit == at && !is_user && best_is_user) {
                    (hit, is_user)
                } else {
                    (at, best_is_user)
                }
            }
        });
    }
    best.map_or((None, false), |(at, is_user)| (Some(at), is_user))
}

/// One stored tactic record, walked as far as its slot blocks allow.
///
/// `record_end` is where the record's own bytes stop: the next signature inside the team block,
/// or the block's end when it is the last record. Nothing here reads past it, so a record whose
/// walk breaks cannot take its slots from the record that follows it.
///
/// # Errors
///
/// The record's name or style label does not decode, or its fixed part runs past the end of the
/// record. The slot blocks are different: a slot that does not decode ends the walk and is
/// reported, because the record after this one starts at the next signature either way.
fn read_tactic_record(
    section: &[u8],
    signature_at: i64,
    record_end: i64,
    layout: &TacticsLayout,
    any_separator: bool,
) -> Result<RawTactic> {
    let mut cursor = signature_at + layout.user_signature.len() as i64;
    let (name, next) = read_text(section, cursor, record_end, layout, "a tactic name")?;
    cursor = next + layout.name_zero_bytes;
    if cursor + layout.team_instruction_bytes > record_end {
        return Err(too_short("a tactic's team instructions"));
    }
    let team_instructions = slice(section, cursor, cursor + layout.team_instruction_bytes)
        .ok_or_else(|| too_short("a tactic's team instructions"))?
        .to_vec();
    cursor += layout.team_instruction_bytes;
    let (style_name, next) =
        read_text(section, cursor, record_end, layout, "a tactic style label")?;
    cursor = next;
    if cursor + layout.style_code_bytes > record_end {
        return Err(too_short("a tactic's style code"));
    }
    let style_code = u32_at(section, cursor).ok_or_else(|| too_short("a tactic's style code"))?;
    cursor += layout.style_code_bytes;
    let mentality_raw = *team_instructions
        .get(layout.mentality_index as usize)
        .ok_or_else(|| {
            layout_mismatch("the mentality byte is outside the record's team instructions")
        })?;
    let mut slots: Vec<TacticSlot> = Vec::with_capacity(layout.slot_count as usize);
    let mut index_bytes: Vec<u8> = Vec::new();
    let mut walk_complete = true;
    for number in 0..layout.slot_count {
        let Some(in_possession) =
            read_slot_block(section, cursor, record_end, layout, false, any_separator)
        else {
            walk_complete = false;
            break;
        };
        let mut out_start = in_possession.end;
        let gap_end = out_start + layout.in_possession_gap_bytes;
        let tag_bytes = layout.slot_tag.len() as i64;
        if layout.in_possession_gap_bytes > 0
            && gap_end + tag_bytes <= record_end
            && !starts_with(section, layout.slot_tag, out_start)
            && starts_with(section, layout.slot_tag, gap_end)
        {
            out_start = gap_end;
        }
        let Some(out_of_possession) =
            read_slot_block(section, out_start, record_end, layout, true, any_separator)
        else {
            walk_complete = false;
            break;
        };
        slots.push(slot_from_pair(
            number as u32,
            &in_possession,
            &out_of_possession,
            layout,
        ));
        if let Some(index) = out_of_possession.position_index {
            index_bytes.push(index);
        }
        cursor = out_of_possession.end;
    }
    let mut sorted_indexes = index_bytes.clone();
    sorted_indexes.sort_unstable();
    let oop_index_permutation = sorted_indexes
        .iter()
        .copied()
        .eq((0..layout.slot_count).map(|number| number as u8));
    Ok(RawTactic {
        name,
        team_instructions,
        mentality_raw,
        style_name,
        style_code,
        slots,
        walk_complete,
        oop_index_permutation,
    })
}

/// A block's records found by the listed signatures, and how many carry the preset one.
fn strict_records(
    section: &[u8],
    selection: &SelectionPart,
    records_end: i64,
    layout: &TacticsLayout,
) -> Result<(Vec<RawTactic>, u32)> {
    let mut tactics = Vec::new();
    let mut presets = 0;
    let mut search_from = selection.end;
    for _ in 0..selection.tactic_count {
        let (Some(signature_at), is_user_record) =
            next_signature(section, search_from, records_end, layout)
        else {
            break;
        };
        search_from = signature_at + layout.user_signature.len() as i64;
        if !is_user_record {
            presets += 1;
        }
        let (next_signature_at, _next_is_user) =
            next_signature(section, search_from, records_end, layout);
        tactics.push(read_tactic_record(
            section,
            signature_at,
            next_signature_at.unwrap_or(records_end),
            layout,
            false,
        )?);
    }
    Ok((tactics, presets))
}

/// What a kept lenient retry read: its records, and what it counts about them.
struct LenientRead {
    records: Vec<RawTactic>,
    presets: u32,
    /// The records under a signature the layout does not list.
    unlisted: u32,
}

/// A block's records with unlisted signature variants read as records too, or None.
///
/// This runs only on a block whose listed signatures fall short of its count and whose routine
/// area walked completely, which bounds the records area. Every place in that area that opens
/// with the signatures' shared lead and holds a whole signature is a candidate record start,
/// listed or not, and each record is bounded by the next candidate. The result is kept only
/// when the first candidate sits where the selection part ends, there are exactly as many
/// candidates as the block's count claims, at least one carries an unlisted signature, and every
/// record decodes whole with its index bytes a permutation of the slot numbers.
///
/// A coincidental lead match inside a record's bytes is itself a candidate: in front of the
/// record's last slot block it cuts that record's walk short, and after it, in the bytes no walk
/// decodes, it adds a candidate the count has no room for unless a real record went unfound.
/// Each of those returns None, and the block keeps its strict result.
fn lenient_records(
    section: &[u8],
    selection: &SelectionPart,
    records_end: i64,
    layout: &TacticsLayout,
) -> Option<LenientRead> {
    let lead = layout
        .user_signature
        .get(..SIGNATURE_LEAD_BYTES)
        .unwrap_or(layout.user_signature);
    let width = layout.user_signature.len() as i64;
    let known = [
        layout.user_signature,
        layout.alternate_signature,
        layout.preset_signature,
    ];
    let mut candidates: Vec<i64> = Vec::new();
    let mut from = selection.end;
    while let Some(at) = find_bytes(section, lead, from, records_end) {
        if at + width <= records_end {
            candidates.push(at);
        }
        from = at + 1;
    }
    if candidates.len() as i64 != selection.tactic_count {
        return None;
    }
    if candidates.first().copied() != Some(selection.end) {
        return None;
    }
    let signatures: Vec<&[u8]> = candidates
        .iter()
        .map(|&at| slice(section, at, at + width).unwrap_or(&[]))
        .collect();
    let unlisted = signatures
        .iter()
        .filter(|signature| !known.contains(*signature))
        .count();
    if unlisted == 0 {
        return None;
    }
    let mut records = Vec::with_capacity(candidates.len());
    let mut presets = 0;
    for (position, &start) in candidates.iter().enumerate() {
        let end = candidates.get(position + 1).copied().unwrap_or(records_end);
        let signature = signatures[position];
        let record =
            read_tactic_record(section, start, end, layout, !known.contains(&signature)).ok()?;
        if !record.walk_complete || !record.oop_index_permutation {
            return None;
        }
        if signature == layout.preset_signature {
            presets += 1;
        }
        records.push(record);
    }
    Some(LenientRead {
        records,
        presets,
        unlisted: unlisted as u32,
    })
}

/// Whether the bytes at `at` are a routine's tail: a flag byte and its four code bytes.
fn is_routine_tail(section: &[u8], at: i64, layout: &TacticsLayout) -> bool {
    let (lowest_flag, highest_flag) = layout.routine_tail_flag_range;
    let (lowest_code, highest_code) = layout.routine_code_byte_range;
    let Some(flag) = byte_at(section, at).map(i64::from) else {
        return false;
    };
    if flag < lowest_flag || flag > highest_flag {
        return false;
    }
    for step in 1..=layout.routine_code_bytes {
        let Some(byte) = byte_at(section, at + step).map(i64::from) else {
            return false;
        };
        if byte < lowest_code || byte > highest_code {
            return false;
        }
    }
    true
}

/// The name a routine terminator ends, decoded backwards by its stored length.
///
/// The shortest length whose stored word sits exactly that many bytes in front of the terminator
/// wins. A slot with no routine stores a length of zero, so an empty name is a routine and not a
/// failure; None means these bytes end no routine at all.
fn read_routine_name(section: &[u8], terminator_at: i64, layout: &TacticsLayout) -> Option<String> {
    let (lowest_length, highest_length) = layout.routine_name_length_range;
    for length in lowest_length..=highest_length {
        let length_at = terminator_at - WORD_BYTES - length;
        if length_at < 0 {
            return None;
        }
        let stored_length = i64::from(u32_at(section, length_at)?);
        if stored_length != length {
            continue;
        }
        let text_at = length_at + WORD_BYTES;
        let bytes = slice(section, text_at, text_at + length)?;
        let Ok(text) = std::str::from_utf8(bytes) else {
            continue;
        };
        if text.chars().any(|character| (character as u32) < 0x20) {
            continue;
        }
        return Some(text.to_owned());
    }
    None
}

/// One routine within a block's routine area, or false when none starts at `cursor`.
fn read_one_routine(
    section: &[u8],
    cursor: &mut i64,
    block_end: i64,
    layout: &TacticsLayout,
    names: &mut Vec<Option<String>>,
) -> bool {
    let stop = block_end.min(*cursor + layout.routine_record_max_bytes);
    // The reference's tail pattern is five bytes wide, so a match consumes all five and the
    // search resumes past it rather than one byte on.
    let mut at = *cursor;
    while at + 5 <= stop {
        if !is_routine_tail(section, at, layout) {
            at += 1;
            continue;
        }
        if let Some(name) = read_routine_name(section, at, layout)
            && at - name.len() as i64 - WORD_BYTES >= *cursor
        {
            let end = at + 1 + layout.routine_code_bytes + 1;
            if end > block_end {
                return false;
            }
            names.push(if name.is_empty() { None } else { Some(name) });
            *cursor = end;
            return true;
        }
        at += 5;
    }
    false
}

/// Every routine of one area, and whether its counted groups walked completely.
fn read_routine_groups(
    section: &[u8],
    area: i64,
    block_end: i64,
    layout: &TacticsLayout,
) -> (Vec<Option<String>>, bool) {
    let mut cursor = area + layout.routine_area_header_bytes;
    let mut block_end = block_end;
    if let (Some(next_record), _is_user) = next_signature(section, cursor, block_end, layout) {
        block_end = next_record;
    }
    let mut names: Vec<Option<String>> = Vec::new();
    for &group_size in layout.routine_group_sizes {
        for _ in 0..group_size {
            if !read_one_routine(section, &mut cursor, block_end, layout, &mut names) {
                return (names, false);
            }
        }
        for _ in 0..group_size {
            if cursor + WORD_BYTES > block_end {
                return (names, false);
            }
            let Some(count) = u32_at(section, cursor) else {
                return (names, false);
            };
            cursor += WORD_BYTES;
            let (lowest_count, highest_count) = layout.routine_group_count_range;
            if !(lowest_count..=highest_count).contains(&i64::from(count)) {
                return (names, false);
            }
            for _ in 0..count {
                if !read_one_routine(section, &mut cursor, block_end, layout, &mut names) {
                    return (names, false);
                }
            }
        }
    }
    (names, true)
}

/// The routines of a block and where its tactic records end.
///
/// A complete counted area is what bounds the records; a marker alone can occur in tactic
/// setting bits. When no candidate completes, the first partial walk is retained for its count,
/// and its position still bounds the tactics, so trailing library records cannot fill a missing
/// record a team block claims.
fn read_routines(
    section: &[u8],
    search_from: i64,
    block_end: i64,
    layout: &TacticsLayout,
) -> (Vec<Option<String>>, bool, i64) {
    let mut first: Option<(Vec<Option<String>>, bool, i64)> = None;
    let mut from = search_from;
    while let Some(area) = find_bytes(section, layout.routine_area_marker, from, block_end) {
        let (names, complete) = read_routine_groups(section, area, block_end, layout);
        if complete {
            return (names, true, area);
        }
        if first.is_none() {
            first = Some((names, false, area));
        }
        from = area + 1;
    }
    first.unwrap_or((Vec::new(), false, block_end))
}

/// Every team block of the managed club, in ascending block start, and what the walk counted.
///
/// Each block is read as far as the structures this reader ships: its selectors, the tactic
/// records its own count claims, and its set-piece routine slots. Records are located by
/// signature and bounded by the next signature, so a record whose slot walk breaks does not move
/// the next one. A block whose listed signatures fall short of its count gets one lenient retry.
///
/// # Errors
///
/// The section is too short to hold its header, a constant a block is built around is not where
/// the layout says it is, a count inside a block runs past the end of the section, or a name
/// does not decode.
fn walk_tactic_blocks(
    section: &[u8],
    club_team_ids: &[u32],
    layout: &TacticsLayout,
) -> Result<(Vec<RawBlock>, WalkCounts)> {
    let (_header_selector, header_blocks) = read_header(section, layout)?;
    let starts = block_starts(section, club_team_ids, layout);
    let stored_starts = stored_block_starts(section, layout);
    let length = section.len() as i64;
    let mut counts = WalkCounts {
        club_team_count: club_team_ids.len() as u32,
        header_blocks,
        ..WalkCounts::default()
    };
    let mut blocks: Vec<RawBlock> = Vec::with_capacity(starts.len());
    for &(block_start, team_id) in &starts {
        // A block ends where the next stored block begins, whichever team that block is for:
        // the manager's national teams have blocks too, and the club index lists none of them.
        let block_end = stored_starts
            .iter()
            .copied()
            .find(|&start| start > block_start)
            .unwrap_or(length);
        let selection = read_selection_part(section, block_start, block_end, layout)?;
        let (routine_names, routines_complete, records_end) =
            read_routines(section, selection.end, block_end, layout);
        let (mut tactics, mut block_presets) =
            strict_records(section, &selection, records_end, layout)?;
        if (tactics.len() as i64) < selection.tactic_count
            && routines_complete
            && let Some(lenient) = lenient_records(section, &selection, records_end, layout)
        {
            tactics = lenient.records;
            block_presets = lenient.presets;
            counts.unlisted_records_read += lenient.unlisted;
        }
        let records_found = tactics.len() as i64;
        counts.preset_tactics += block_presets;
        if selection.tactic_count > 0 {
            counts.tactic_blocks += 1;
            if records_found == selection.tactic_count {
                counts.tactic_blocks_count_matching += 1;
            }
        } else {
            counts.empty_tactic_blocks += 1;
            counts.flagged_tactic_counts += u32::from(selection.count_flagged);
        }
        counts.missing_tactics += (selection.tactic_count - records_found).max(0) as u32;
        if routines_complete {
            counts.routine_blocks_complete += 1;
        }
        blocks.push(RawBlock {
            team_id,
            tactics,
            routine_names,
            selectors: selection.selectors,
            selection_slots: selection.slots,
        });
    }
    counts.blocks_found = blocks.len() as u32;
    counts.routine_blocks = blocks.len() as u32;
    // The stored blocks are counted only when the first sits where the header ends, so a scan
    // that has drifted off the real blocks cannot agree with the header by accident.
    counts.stored_blocks = if stored_starts.first().copied() == Some(layout.first_block_offset) {
        stored_starts.len() as u32
    } else {
        0
    };
    counts.stored_club_blocks = if counts.stored_blocks > 0 {
        let club_team_ids: HashSet<u32> = club_team_ids.iter().copied().collect();
        stored_starts
            .iter()
            .filter(|&&start| {
                u32_at(section, start).is_some_and(|team_id| club_team_ids.contains(&team_id))
            })
            .count() as u32
    } else {
        0
    };
    Ok((blocks, counts))
}

/// (club uid, club name, team slot) of a team, empty where no club lists it.
///
/// A team another club fields for the club that controls it belongs to the controlling club, the
/// same rule players follow, so the affiliate map is tried before the club's own teams.
fn team_fields(team_id: u32, clubs: &ClubIndex) -> (Option<u32>, Option<String>, Option<u32>) {
    let found = clubs
        .affiliate_team_to_club
        .get(&team_id)
        .or_else(|| clubs.team_to_club.get(&team_id));
    let Some(&(club_uid, team_slot)) = found else {
        return (None, None, None);
    };
    (
        Some(club_uid),
        clubs.club(club_uid).map(|club| club.name.clone()),
        Some(team_slot),
    )
}

/// The player record a stored selector names: its uid and its position in the record arrays.
fn resolve_selector(
    selector: u32,
    position_by_pindex: &HashMap<u32, usize>,
    uids: &[u32],
) -> Option<(u32, usize)> {
    let pindex = usize::try_from(i64::from(selector) - 1).ok()?;
    let position = position_by_pindex.get(&(pindex as u32)).copied()?;
    let uid = uids.get(position).copied()?;
    Some((uid, position))
}

/// The three tables, and the counts the summaries report, from the blocks the walk read.
fn build_tables(
    blocks: Vec<RawBlock>,
    clubs: &ClubIndex,
    players: &PlayerTable,
    player_records: &PlayerRecords,
    managed_club_uid: u32,
    layout: &TacticsLayout,
    counts: WalkCounts,
) -> (
    Vec<Tactic>,
    Vec<SetPieceRoutine>,
    Vec<Selection>,
    TacticStats,
) {
    let position_by_pindex: HashMap<u32, usize> = player_records
        .pindexes
        .iter()
        .enumerate()
        .map(|(position, &pindex)| (pindex, position))
        .collect();
    let position_by_uid: HashMap<u32, usize> = players
        .players
        .iter()
        .enumerate()
        .map(|(position, player)| (player.uid, position))
        .collect();
    let club_of_selector = |selector: u32| -> Option<u32> {
        let (uid, _position) =
            resolve_selector(selector, &position_by_pindex, &player_records.uids)?;
        position_by_uid
            .get(&uid)
            .and_then(|&at| players.players.get(at))
            .and_then(|player| player.club_uid)
    };
    let mut stats = TacticStats {
        club_team_count: counts.club_team_count,
        header_blocks: counts.header_blocks,
        stored_blocks: counts.stored_blocks,
        stored_club_blocks: counts.stored_club_blocks,
        blocks_found: counts.blocks_found,
        tactic_blocks: counts.tactic_blocks,
        tactic_blocks_count_matching: counts.tactic_blocks_count_matching,
        empty_tactic_blocks: counts.empty_tactic_blocks,
        flagged_tactic_counts: counts.flagged_tactic_counts,
        missing_tactics: counts.missing_tactics,
        preset_tactics: counts.preset_tactics,
        unlisted_records_read: counts.unlisted_records_read,
        routine_blocks: counts.routine_blocks,
        routine_blocks_complete: counts.routine_blocks_complete,
        ..TacticStats::default()
    };
    let mut tactics = Vec::new();
    let mut routines = Vec::new();
    let mut selections = Vec::new();
    for block in blocks {
        let (club_uid, club_name, team_slot) = team_fields(block.team_id, clubs);
        for (index, raw) in block.tactics.into_iter().enumerate() {
            stats.slot_walks_incomplete += u32::from(!raw.walk_complete);
            stats.index_permutations_missing += u32::from(!raw.oop_index_permutation);
            tactics.push(Tactic {
                club_uid,
                club_name: club_name.clone(),
                team_id: block.team_id,
                team_slot,
                index: index as u32,
                name: raw.name,
                style_name: raw.style_name,
                mentality: raw.mentality_raw,
                slots: raw.slots,
                team_instructions: raw.team_instructions,
                style_code: raw.style_code,
            });
        }
        for (slot, name) in block.routine_names.into_iter().enumerate() {
            stats.named_routines += u32::from(name.is_some());
            routines.push(SetPieceRoutine {
                club_uid,
                club_name: club_name.clone(),
                team_id: block.team_id,
                team_slot,
                slot: slot as u32,
                name,
            });
        }
        for selector in block.selectors {
            stats.selectors += 1;
            let Some(club) = club_of_selector(selector) else {
                continue;
            };
            stats.selectors_resolved += 1;
            if club == managed_club_uid {
                stats.selectors_at_club += 1;
            }
        }
        for (place, selector) in block.selection_slots.into_iter().enumerate() {
            if selector == MISSING_REFERENCE {
                continue;
            }
            stats.picks += 1;
            let substitute = place as i64 >= layout.slot_count;
            let mut player_uid = None;
            let mut player_name = None;
            if let Some((uid, _position)) =
                resolve_selector(selector, &position_by_pindex, &player_records.uids)
            {
                stats.picks_resolved += 1;
                player_uid = Some(uid);
                if let Some(player) = position_by_uid
                    .get(&uid)
                    .and_then(|&at| players.players.get(at))
                {
                    player_name = player.name.clone();
                    if player.club_uid == Some(managed_club_uid) {
                        stats.picks_at_club += 1;
                    }
                }
            }
            selections.push(Selection {
                club_uid,
                club_name: club_name.clone(),
                team_id: block.team_id,
                team_slot,
                substitute,
                slot: if substitute {
                    place as i64 - layout.slot_count
                } else {
                    place as i64
                },
                player_uid,
                player_name,
            });
        }
    }
    (tactics, routines, selections, stats)
}

/// Decode the three tables of one save, from one walk over `tactics_man`.
///
/// The managed club's own reader runs first, and a save whose manager runs no club reads three
/// empty tables: nothing in the section is judged then, exactly as the reference leaves them.
pub(crate) fn read_tables(session: &ReadSession<'_>) -> Result<TacticsTables> {
    let layout = tactics_layout_for(session.info)?;
    let started = Instant::now();
    let section = session.container.section(SECTION)?;
    let section_ms = started.elapsed().as_secs_f64() * 1000.0;
    let Some(managed_club_uid) = session
        .managed_clubs()?
        .clubs
        .first()
        .map(|club| club.club_uid)
    else {
        return Ok(TacticsTables::empty(section_ms));
    };
    let started = Instant::now();
    let clubs = session.clubs()?;
    let players = session.players()?;
    let player_records = &session.player_index()?.records;
    let club_team_ids: Vec<u32> = clubs
        .index
        .club(managed_club_uid)
        .map(|club| club.teams.iter().map(|team| team.team_id).collect())
        .unwrap_or_default();
    let (blocks, counts) = walk_tactic_blocks(&section, &club_team_ids, layout)?;
    let walk_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let (tactics, set_pieces, selections, stats) = build_tables(
        blocks,
        &clubs.index,
        &players.table,
        player_records,
        managed_club_uid,
        layout,
        counts,
    );
    let build_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(TacticsTables {
        tactics,
        set_pieces,
        selections,
        stats,
        managed_club: true,
        section_ms,
        walk_ms,
        build_ms,
    })
}

/// The `tactics` table of one open save.
pub(crate) fn read_tactics(session: &ReadSession<'_>) -> Result<TableRead> {
    let tables = session.tactics_tables()?;
    Ok(TableRead {
        rows: tables.tactics_json_lines(),
        summary: tables.tactics_summary(),
    })
}

/// The `set-pieces` table of one open save.
pub(crate) fn read_set_pieces(session: &ReadSession<'_>) -> Result<TableRead> {
    let tables = session.tactics_tables()?;
    Ok(TableRead {
        rows: tables.set_pieces_json_lines(),
        summary: tables.set_pieces_summary(),
    })
}

/// The `selections` table of one open save.
pub(crate) fn read_selections(session: &ReadSession<'_>) -> Result<TableRead> {
    let tables = session.tactics_tables()?;
    Ok(TableRead {
        rows: tables.selections_json_lines(),
        summary: tables.selections_summary(),
    })
}

#[cfg(test)]
mod tests;
