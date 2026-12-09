//! Shared decoder for player and staff contract records.

use std::collections::HashMap;

use crate::bytes::{byte_at, rfind_bytes, starts_with, u16_at, u32_at};
use crate::clubs::ClubIndex;
use crate::container::{Error, Result};
use crate::info::{Date, decode_date};
use crate::layouts::ContractLayout;

/// The tail codes a staff row ships beside its contract type; the four exist together, with
/// the tail they are read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContractTail {
    /// The byte a player's squad status is read from, exported raw as `contract_e36`.
    pub(crate) squad_status: u8,
    pub(crate) e37: u8,
    pub(crate) e38: u8,
    pub(crate) e39: u8,
    pub(crate) at: i64,
    clauses: Option<(i64, i64)>,
}

/// One registration record, with offsets for the details needed by the player table.
///
/// A record with no tail carries none of a contract's own fields, so it is never a job; a
/// contract type exists only where a clause table framed the head it sits in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChainRecord {
    pub(crate) club_uid: Option<u32>,
    pub(crate) team_id: u32,
    pub(crate) wage: u32,
    pub(crate) start: Option<Date>,
    pub(crate) end: Option<Date>,
    pub(crate) tail: Option<ContractTail>,
    pub(crate) contract_type: Option<u8>,
}

impl ChainRecord {
    /// Whether a tail parsed, which is what makes this a record with terms at all.
    pub(crate) fn has_terms(&self) -> bool {
        self.tail.is_some()
    }
}

/// Decodes the contract chain records a staff row reads, for one save.
///
/// Every offset, sentinel and needle the hot path uses is computed once here from the layout,
/// so decoding a record never repeats a layout lookup or a team-to-club join.
pub(crate) struct ContractDecoder<'a> {
    pub(super) layout: &'a ContractLayout,
    /// Team id to the club that fields the team, which is the club a record at that team is
    /// with: a team an affiliate club stores counts for the club that controls it.
    club_by_team_id: HashMap<u32, u32>,
    /// The sentinel byte and word, laid out contiguously so one search finds both.
    tail_signature: Vec<u8>,
    /// The tail struct's own extent, from its first byte through its event count.
    tail_extent: i64,
    /// `FF` run, `00` run and count byte per possible clause count, matched as one needle.
    clause_prefixes: Vec<Vec<u8>>,
    /// The same needles from the zero run on, for the fallback's marker forms.
    clause_count_needles: Vec<Vec<u8>>,
    clause_ff_run: Vec<u8>,
    clause_team_marker_id_ff: Vec<u8>,
    clause_team_marker_id_zeros: Vec<u8>,
    clause_team_marker_zero_run: Vec<u8>,
    clause_competition_item_prefix: Vec<u8>,
    clause_award_item_prefix: Vec<u8>,
    clause_trailer: Vec<u8>,
    /// Where the head struct starts, from the lowest of its field offsets, and how wide it is.
    head_start: i64,
    head_extent: i64,
}

impl<'a> ContractDecoder<'a> {
    pub(crate) fn new(layout: &'a ContractLayout, club_index: &ClubIndex) -> Self {
        let mut club_by_team_id = HashMap::with_capacity(club_index.team_to_club.len());
        for (&team_id, &(storing_club_uid, _slot)) in &club_index.team_to_club {
            let fielding_club_uid = club_index
                .affiliate_team_to_club
                .get(&team_id)
                .map(|&(club_uid, _slot)| club_uid)
                .unwrap_or(storing_club_uid);
            club_by_team_id.insert(team_id, fielding_club_uid);
        }
        let mut tail_signature = vec![layout.tail_sentinel_byte_value as u8];
        tail_signature.extend_from_slice(&(layout.tail_sentinel_word_value as u32).to_le_bytes());
        let mut clause_prefixes = Vec::with_capacity(layout.clause_max_count as usize + 1);
        for count in 0..=layout.clause_max_count {
            let mut prefix = vec![0xffu8; layout.clause_ff_count as usize];
            prefix.extend(std::iter::repeat_n(0u8, layout.clause_zero_count as usize));
            prefix.push(count as u8);
            clause_prefixes.push(prefix);
        }
        let clause_count_needles: Vec<Vec<u8>> = clause_prefixes
            .iter()
            .map(|prefix| prefix[layout.clause_ff_count as usize..].to_vec())
            .collect();
        let head_start = [
            layout.head_gate_offset,
            layout.head_type_offset,
            layout.head_money_a_offset,
            layout.head_money_b_offset,
            layout.head_money_c_offset,
        ]
        .into_iter()
        .min()
        .unwrap_or(0);
        let head_end = [
            (layout.head_gate_offset, 2),
            (layout.head_type_offset, 1),
            (layout.head_money_a_offset, 4),
            (layout.head_money_b_offset, 4),
            (layout.head_money_c_offset, 4),
        ]
        .into_iter()
        .map(|(offset, bytes)| offset + bytes)
        .max()
        .unwrap_or(0);
        Self {
            layout,
            club_by_team_id,
            tail_signature,
            tail_extent: layout.tail_event_count_offset + 4,
            clause_prefixes,
            clause_count_needles,
            clause_ff_run: vec![0xffu8; layout.clause_ff_count as usize],
            clause_team_marker_id_ff: vec![0xffu8; layout.clause_team_marker_id_bytes as usize],
            clause_team_marker_id_zeros: vec![0u8; layout.clause_team_marker_id_bytes as usize],
            clause_team_marker_zero_run: vec![
                0u8;
                (layout.clause_ff_count - layout.clause_team_marker_id_bytes)
                    as usize
            ],
            clause_competition_item_prefix: layout.clause_competition_item_prefix.to_vec(),
            clause_award_item_prefix: layout.clause_award_item_prefix.to_vec(),
            clause_trailer: vec![0u8; layout.clause_trailer_bytes as usize],
            head_start,
            head_extent: head_end - head_start,
        }
    }

    /// Decode one chain record from its tag offset alone.
    ///
    /// Read the fields used by staff and contract selection. Clause entries and the rest of
    /// the terms are read only after the player reader has selected this record.
    pub(crate) fn decode_chain_record(
        &self,
        game_db: &[u8],
        tag_offset: i64,
    ) -> Result<ChainRecord> {
        let layout = self.layout;
        let fixed_fields_end = tag_offset + layout.team_id_offset.max(layout.wage_offset) + 4;
        if tag_offset + layout.team_id_offset < 0 || fixed_fields_end > game_db.len() as i64 {
            return Err(Error::Corrupt(format!(
                "game_db: a contract chain record at offset {tag_offset} needs bytes up to offset \
                 {fixed_fields_end}, past the end of the section"
            )));
        }
        let team_id = u32_at(game_db, tag_offset + layout.team_id_offset).unwrap_or(0);
        let wage = u32_at(game_db, tag_offset + layout.wage_offset).unwrap_or(0);
        let club_uid = self.club_uid(team_id);
        let start_at = tag_offset + layout.start_offset;
        let start = if start_at >= 0 {
            decode_date(game_db, start_at as u64)
        } else {
            None
        };
        let Some(tail_offset) = self.locate_tail(game_db, tag_offset) else {
            return Ok(ChainRecord {
                club_uid,
                team_id,
                wage,
                start,
                end: None,
                tail: None,
                contract_type: None,
            });
        };
        let end = decode_date(game_db, (tail_offset + layout.tail_end_offset) as u64);
        let clauses = self
            .locate_clause_base(game_db, tail_offset)
            .or_else(|| self.locate_clause_base_fallback(game_db, tail_offset));
        let tail = ContractTail {
            squad_status: byte_at(game_db, tail_offset + layout.tail_squad_status_offset)
                .unwrap_or(0),
            e37: byte_at(game_db, tail_offset + layout.tail_e37_offset).unwrap_or(0),
            e38: byte_at(game_db, tail_offset + layout.tail_e38_offset).unwrap_or(0),
            e39: byte_at(game_db, tail_offset + layout.tail_e39_offset).unwrap_or(0),
            at: tail_offset,
            clauses,
        };
        let contract_type = clauses.and_then(|(base, _count)| self.read_head(game_db, base));
        Ok(ChainRecord {
            club_uid,
            team_id,
            wage,
            start,
            end,
            tail: Some(tail),
            contract_type,
        })
    }

    pub(crate) fn club_uid(&self, team_id: u32) -> Option<u32> {
        self.club_by_team_id.get(&team_id).copied()
    }

    pub(super) fn read_terms(
        &self,
        game_db: &[u8],
        record: &ChainRecord,
    ) -> Result<Option<super::model::Terms>> {
        use super::model::{Clause, Terms};

        let Some(tail) = record.tail else {
            return Ok(None);
        };
        let layout = self.layout;
        let read_word = |offset| u32_at(game_db, tail.at + offset);
        let (clauses, money) = match tail.clauses {
            Some((base, count)) => {
                let entries = base + layout.clause_entries_offset;
                let mut clauses = Vec::with_capacity(count as usize);
                for index in 0..count {
                    let at = entries + index * layout.clause_entry_bytes;
                    let read_error = || {
                        Error::Corrupt(format!(
                            "game_db: a contract clause at offset {at} is truncated"
                        ))
                    };
                    let value =
                        u32_at(game_db, at + layout.clause_value_offset).ok_or_else(read_error)?;
                    let parameter = u16_at(game_db, at + layout.clause_parameter_offset)
                        .ok_or_else(read_error)?;
                    let code =
                        u16_at(game_db, at + layout.clause_kind_offset).ok_or_else(read_error)?;
                    clauses.push(Clause {
                        code,
                        parameter: (parameter != u16::MAX).then_some(parameter),
                        value: (value != u32::MAX).then_some(value),
                    });
                }
                let money = record.contract_type.map(|_| {
                    [
                        u32_at(game_db, base + layout.head_money_a_offset).unwrap_or_default(),
                        u32_at(game_db, base + layout.head_money_b_offset).unwrap_or_default(),
                        u32_at(game_db, base + layout.head_money_c_offset).unwrap_or_default(),
                    ]
                });
                (clauses, money)
            }
            None => (Vec::new(), None),
        };
        Ok(Some(Terms {
            squad_status: tail.squad_status,
            kind: record.contract_type,
            event_count: read_word(layout.tail_event_count_offset).unwrap_or_default(),
            clauses,
            money,
            e2: u16_at(game_db, tail.at + layout.tail_e2_offset).unwrap_or_default(),
            e8: read_word(layout.tail_e8_offset).unwrap_or_default(),
            e12: read_word(layout.tail_e12_offset).unwrap_or_default(),
            e16: read_word(layout.tail_e16_offset).unwrap_or_default(),
            e20: read_word(layout.tail_e20_offset).unwrap_or_default(),
            e24: read_word(layout.tail_e24_offset).unwrap_or_default(),
            e37: tail.e37,
            e38: tail.e38,
            e39: tail.e39,
        }))
    }

    /// The tail start offset, or None when no candidate's checks all pass.
    ///
    /// A candidate is a tail only when its first two bytes are zero, the signature sits at its
    /// fixed offset, the whole tail struct fits, and the stored event count equals the
    /// candidate's own count. Count zero is tried directly first; failing that, the signature
    /// is searched right to left, so candidates come back in ascending count order.
    fn locate_tail(&self, game_db: &[u8], chain_tag_offset: i64) -> Option<i64> {
        let layout = self.layout;
        let first_candidate = chain_tag_offset - layout.tail_base_offset;
        if first_candidate < 0 {
            return None;
        }
        let buffer_length = game_db.len() as i64;
        let signature_offset = layout.tail_sentinel_byte_offset;
        let event_count_offset = layout.tail_event_count_offset;
        if first_candidate + self.tail_extent <= buffer_length
            && byte_at(game_db, first_candidate) == Some(0)
            && byte_at(game_db, first_candidate + 1) == Some(0)
            && starts_with(
                game_db,
                &self.tail_signature,
                first_candidate + signature_offset,
            )
            && u32_at(game_db, first_candidate + event_count_offset) == Some(0)
        {
            return Some(first_candidate);
        }
        let step_bytes = layout.tail_step_bytes;
        let mut lowest_candidate = first_candidate - step_bytes * layout.tail_max_event_count;
        lowest_candidate = lowest_candidate.max(0);
        // Bounds the search to distances of at least one step, since count zero was tried.
        let search_end =
            first_candidate - step_bytes + signature_offset + self.tail_signature.len() as i64;
        let signature_start = lowest_candidate + signature_offset;
        let mut search_end = search_end;
        while search_end > signature_start {
            let Some(signature_hit) =
                rfind_bytes(game_db, &self.tail_signature, signature_start, search_end)
            else {
                break;
            };
            let candidate = signature_hit - signature_offset;
            let distance = first_candidate - candidate;
            if distance % step_bytes == 0
                && candidate + self.tail_extent <= buffer_length
                && byte_at(game_db, candidate) == Some(0)
                && byte_at(game_db, candidate + 1) == Some(0)
            {
                let event_count = distance / step_bytes;
                if u32_at(game_db, candidate + event_count_offset) == Some(event_count as u32) {
                    return Some(candidate);
                }
            }
            // The end is exclusive, so this still reaches a hit that overlaps the one tried.
            search_end = signature_hit + 4;
        }
        None
    }

    /// (base, count) of the clause table, checking the cheap count byte before the needle.
    fn locate_clause_base(&self, game_db: &[u8], tail_offset: i64) -> Option<(i64, i64)> {
        let layout = self.layout;
        let buffer_length = game_db.len() as i64;
        for count in 0..=layout.clause_max_count {
            let base = tail_offset - layout.clause_step_bytes * count;
            let ff_start = base + layout.clause_ff_offset;
            if ff_start < 0 {
                return None;
            }
            let count_at = base + layout.clause_count_offset;
            if count_at < buffer_length
                && byte_at(game_db, count_at) == Some(count as u8)
                && starts_with(game_db, &self.clause_prefixes[count as usize], ff_start)
            {
                return Some((base, count));
            }
        }
        None
    }

    /// (base, count) of the clause table nearest the tail start that ends exactly there.
    ///
    /// Used when the fast locator finds nothing, which happens when bonus lists sit between
    /// the entries and the tail, or when the marker holds a team id. A base has only one
    /// forward reading, so the search works back from the tail: each way the award list can
    /// end at the trailer fixes where the competition list ends, each competition count then
    /// fixes where the entries end, and each clause count then fixes one base.
    fn locate_clause_base_fallback(&self, game_db: &[u8], tail_offset: i64) -> Option<(i64, i64)> {
        let layout = self.layout;
        let trailer_start = tail_offset - self.clause_trailer.len() as i64;
        let flag_bytes = layout.clause_award_flag_bytes;
        let absent_flag_offset = trailer_start - flag_bytes;
        if absent_flag_offset < 0 || !starts_with(game_db, &self.clause_trailer, trailer_start) {
            return None;
        }
        let mut award_list_starts: Vec<i64> = Vec::new();
        if u32_at(game_db, absent_flag_offset) == Some(0) {
            award_list_starts.push(absent_flag_offset);
        }
        let award_count_bytes = layout.clause_award_count_bytes;
        for award_count in 0..=layout.clause_award_max_count {
            let award_items_start = trailer_start - layout.clause_award_item_bytes * award_count;
            let award_count_offset = award_items_start - award_count_bytes;
            let flag_offset = award_count_offset - flag_bytes;
            if flag_offset < 0 {
                break;
            }
            if u32_at(game_db, award_count_offset) == Some(award_count as u32)
                && byte_at(game_db, flag_offset) == Some(1)
                && (0..award_count).all(|index| {
                    starts_with(
                        game_db,
                        &self.clause_award_item_prefix,
                        award_items_start + layout.clause_award_item_bytes * index,
                    )
                })
            {
                award_list_starts.push(flag_offset);
            }
        }
        let competition_count_bytes = layout.clause_competition_count_bytes;
        let mut nearest: Option<(i64, i64)> = None;
        for award_list_start in award_list_starts {
            for competition_count in 0..=layout.clause_competition_max_count {
                let competition_items_start =
                    award_list_start - layout.clause_competition_item_bytes * competition_count;
                let entries_end = competition_items_start - competition_count_bytes;
                if entries_end < 0 {
                    break;
                }
                if byte_at(game_db, entries_end) != Some(competition_count as u8)
                    || !(0..competition_count).all(|index| {
                        starts_with(
                            game_db,
                            &self.clause_competition_item_prefix,
                            competition_items_start + layout.clause_competition_item_bytes * index,
                        )
                    })
                {
                    continue;
                }
                for clause_count in 0..=layout.clause_max_count {
                    let base = entries_end
                        - layout.clause_entries_offset
                        - layout.clause_entry_bytes * clause_count;
                    let marker_offset = base + layout.clause_ff_offset;
                    if marker_offset < 0 || nearest.is_some_and(|(at, _)| base <= at) {
                        break;
                    }
                    if starts_with(
                        game_db,
                        &self.clause_count_needles[clause_count as usize],
                        base + layout.clause_zero_offset,
                    ) && (starts_with(game_db, &self.clause_ff_run, marker_offset)
                        || (!starts_with(game_db, &self.clause_team_marker_id_ff, marker_offset)
                            && !starts_with(
                                game_db,
                                &self.clause_team_marker_id_zeros,
                                marker_offset,
                            )
                            && starts_with(
                                game_db,
                                &self.clause_team_marker_zero_run,
                                marker_offset + self.clause_team_marker_id_ff.len() as i64,
                            )))
                    {
                        nearest = Some((base, clause_count));
                        break;
                    }
                }
            }
        }
        nearest
    }

    /// The head's contract type, or None when the gate word in front of it is not the layout's.
    fn read_head(&self, game_db: &[u8], base: i64) -> Option<u8> {
        let head_offset = base + self.head_start;
        if head_offset < 0 || head_offset + self.head_extent > game_db.len() as i64 {
            return None;
        }
        let gate = u16_at(
            game_db,
            head_offset + (self.layout.head_gate_offset - self.head_start),
        )?;
        if gate as i64 != self.layout.head_gate_value {
            return None;
        }
        byte_at(
            game_db,
            head_offset + (self.layout.head_type_offset - self.head_start),
        )
    }
}

#[cfg(test)]
mod tests;
