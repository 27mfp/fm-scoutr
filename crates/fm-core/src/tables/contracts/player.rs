//! Finds a player's contract records and selects the one in force at the save's clock.

use std::cmp::Reverse;

use crate::bytes::{find_bytes, slice, starts_with, u32_at};
use crate::clubs::ClubIndex;
use crate::container::Result;
use crate::info::{Date, decode_date};
use crate::players::{Player, PlayerWindow};

use super::chain::{ChainRecord, ContractDecoder};
use super::model::{Contract, EndSource, Loan, Registration};

/// Exact byte offsets in `game_db` of a player's active contract and loan fixed-width fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContractOffsets {
    pub(crate) wage: u64,
    pub(crate) start: Option<u64>,
    pub(crate) end: Option<u64>,
    pub(crate) squad_status: Option<u64>,
    pub(crate) loan_end: Option<u64>,
}

struct LocatedRecord {
    at: i64,
    record: ChainRecord,
}

impl ContractDecoder<'_> {
    pub(crate) fn player_contract(
        &self,
        game_db: &[u8],
        window: PlayerWindow,
        player: &Player,
        clubs: &ClubIndex,
        clock: Date,
    ) -> Result<Option<Contract>> {
        let records = self.find_chain(game_db, window)?;
        let has_terms = records.iter().any(|entry| entry.record.has_terms());
        let (fallback_start, fallback_end) = if has_terms {
            (None, None)
        } else {
            self.fallback_dates(game_db, window)
        };

        if records.is_empty() && fallback_start.is_none() {
            return Ok(None);
        }

        let fallback_current_end = fallback_end.filter(|end| *end >= clock);
        let retained_nonterms = !has_terms
            && player.team_id.is_none()
            && fallback_current_end.is_none()
            && records
                .iter()
                .all(|entry| self.is_retained_nonterms(game_db, window, entry));
        let selected_index = if retained_nonterms {
            None
        } else {
            select_contract(&records, clock, player.club_uid)
        };
        let selected = selected_index.map(|index| &records[index].record);
        let (end, end_source) = match (selected.and_then(|record| record.end), fallback_current_end)
        {
            (Some(end), _) => (Some(end), EndSource::Contract),
            (None, Some(end)) => (Some(end), EndSource::PlayerRecord),
            (None, None) => (None, EndSource::None),
        };
        let club_name = |uid| clubs.club(uid).map(|club| club.name.clone());
        let loan = self.player_loan(game_db, &records, player, selected, clock, club_name);
        let terms = match selected {
            Some(record) => self.read_terms(game_db, record)?,
            None => None,
        };
        Ok(Some(Contract {
            player_uid: player.uid,
            player_name: player.name.clone(),
            start: if records.is_empty() {
                fallback_start
            } else {
                selected.and_then(|record| record.start)
            },
            end,
            end_source,
            terms,
            loan,
            selected_index,
            chain: records
                .into_iter()
                .map(|entry| {
                    let record = entry.record;
                    Registration {
                        club_uid: record.club_uid,
                        club_name: record.club_uid.and_then(club_name),
                        team_id: record.team_id,
                        wage: record.wage,
                        start: record.start,
                        end: record.end,
                        has_terms: record.has_terms(),
                    }
                })
                .collect(),
        }))
    }

    /// Locate the byte offsets of a player's active contract (and active loan, if any) in `game_db`
    /// using the exact same chain-selection logic as [`Self::player_contract`].
    pub(crate) fn locate_player_offsets(
        &self,
        game_db: &[u8],
        window: PlayerWindow,
        player: &Player,
        clock: Date,
    ) -> Result<Option<ContractOffsets>> {
        let records = self.find_chain(game_db, window)?;
        let has_terms = records.iter().any(|entry| entry.record.has_terms());
        let (_fallback_start, fallback_end) = if has_terms {
            (None, None)
        } else {
            self.fallback_dates(game_db, window)
        };
        if records.is_empty() {
            return Ok(None);
        }
        let fallback_current_end = fallback_end.filter(|end| *end >= clock);
        let retained_nonterms = !has_terms
            && player.team_id.is_none()
            && fallback_current_end.is_none()
            && records
                .iter()
                .all(|entry| self.is_retained_nonterms(game_db, window, entry));
        let selected_index = if retained_nonterms {
            None
        } else {
            select_contract(&records, clock, player.club_uid)
        };
        let Some(entry) = selected_index.map(|index| &records[index]) else {
            return Ok(None);
        };
        let layout = self.layout;
        let wage = u64::try_from(entry.at + layout.wage_offset).ok();
        let Some(wage) = wage else {
            return Ok(None);
        };
        let start_at = entry.at + layout.start_offset;
        let start = (start_at >= 0 && date_at(game_db, start_at).is_some())
            .then(|| u64::try_from(start_at).ok())
            .flatten();
        let end = entry.record.tail.and_then(|tail| {
            let at = tail.at + layout.tail_end_offset;
            (at >= 0 && date_at(game_db, at).is_some())
                .then(|| u64::try_from(at).ok())
                .flatten()
        });
        let squad_status = entry
            .record
            .tail
            .and_then(|tail| u64::try_from(tail.at + layout.tail_squad_status_offset).ok());
        let loan_end =
            self.locate_loan_end_offset(game_db, &records, player, Some(&entry.record), clock);
        Ok(Some(ContractOffsets {
            wage,
            start,
            end,
            squad_status,
            loan_end,
        }))
    }

    fn find_chain(&self, game_db: &[u8], window: PlayerWindow) -> Result<Vec<LocatedRecord>> {
        let layout = self.layout;
        let start = (window.start + layout.chain_window_start_offset).max(0);
        let end = if window.is_last {
            window.end
        } else {
            window.end + layout.chain_window_end_offset
        }
        .max(start);
        let selector = (window.pindex + 1).to_le_bytes();
        let mut records = Vec::new();
        let mut search = start + layout.selector_offset;
        let search_end = end + layout.selector_offset;
        while let Some(hit) = find_bytes(game_db, &selector, search, search_end) {
            search = hit + 1;
            let at = hit - layout.selector_offset;
            if starts_with(game_db, layout.tag, at) || self.is_date_marked(game_db, at) {
                records.push(LocatedRecord {
                    at,
                    record: self.decode_chain_record(game_db, at)?,
                });
            }
        }
        Ok(records)
    }

    fn is_date_marked(&self, game_db: &[u8], at: i64) -> bool {
        date_at(game_db, at).is_some()
            && date_at(game_db, at + self.layout.start_offset).is_some()
            && u32_at(game_db, at + self.layout.team_id_offset)
                .and_then(|id| self.club_uid(id))
                .is_some()
    }

    fn fallback_dates(&self, game_db: &[u8], window: PlayerWindow) -> (Option<Date>, Option<Date>) {
        let layout = self.layout;
        let start = window.start + layout.fallback_start_from_record;
        let mut limit = window.end - layout.fallback_end_margin;
        if let Some(object_end) = window.object_end {
            limit = limit.min(object_end);
        }
        let limit = limit.max(start);
        let mut search = start;
        let mut best = (None, None);
        while let Some(hit) = find_bytes(game_db, &[0xff; 4], search, limit) {
            search = hit + 1;
            let at = hit + 8;
            if at + layout.fallback_gate_length > limit {
                continue;
            }
            let nonzero = at + layout.fallback_nonzero_offset;
            if !slice(game_db, nonzero, nonzero + layout.fallback_nonzero_length)
                .is_some_and(|bytes| bytes.iter().any(|byte| *byte != 0))
            {
                continue;
            }
            let Some(end) = date_at(game_db, at + layout.fallback_end_date_offset) else {
                continue;
            };
            if best.1.is_some_and(|previous| end <= previous) {
                continue;
            }
            if let Some(start) = date_at(game_db, at + layout.fallback_start_date_offset)
                && start < end
            {
                best = (Some(start), Some(end));
            }
        }
        best
    }

    fn is_retained_nonterms(
        &self,
        game_db: &[u8],
        window: PlayerWindow,
        entry: &LocatedRecord,
    ) -> bool {
        let layout = self.layout;
        let at = entry.at - layout.tail_base_offset;
        let extent = [
            layout.nonterms_block_prefix.len() as i64,
            layout.tail_end_offset + 4,
            layout.tail_printed_start_offset + layout.tag.len() as i64,
            layout.tail_event_count_offset + 4,
        ]
        .into_iter()
        .max()
        .unwrap_or_default();
        at >= window.start
            && at + extent <= window.end.min(game_db.len() as i64)
            && starts_with(game_db, layout.nonterms_block_prefix, at)
            && starts_with(game_db, layout.tag, at + layout.tail_printed_start_offset)
            && u32_at(game_db, at + layout.tail_event_count_offset) == Some(0)
            && date_at(game_db, at + layout.tail_end_offset).is_some()
    }

    fn player_loan(
        &self,
        game_db: &[u8],
        records: &[LocatedRecord],
        player: &Player,
        selected: Option<&ChainRecord>,
        clock: Date,
        club_name: impl Fn(u32) -> Option<String>,
    ) -> Loan {
        let (Some(current_club), Some(parent_club)) =
            (player.club_uid, selected.and_then(|record| record.club_uid))
        else {
            return Loan::default();
        };
        let dates = if current_club == parent_club {
            None
        } else {
            let current = records
                .iter()
                .filter(|entry| entry.record.club_uid == Some(current_club))
                .filter(|entry| entry.record.start.is_none_or(|start| start <= clock))
                .max_by_key(|entry| (entry.record.start.unwrap_or(clock), entry.at));
            current
                .filter(|entry| !entry.record.has_terms())
                .and_then(|entry| self.loan_dates(game_db, entry.at, clock))
        };
        match dates {
            Some((start, end)) => Loan {
                on_loan: Some(true),
                parent_club_uid: Some(parent_club),
                parent_club_name: club_name(parent_club),
                start,
                end: Some(end),
            },
            None => Loan {
                on_loan: Some(false),
                ..Loan::default()
            },
        }
    }

    fn loan_dates(&self, game_db: &[u8], tag: i64, clock: Date) -> Option<(Option<Date>, Date)> {
        let (at, start, end) = self.locate_loan_block(game_db, tag, clock)?;
        let _ = at;
        Some((start, end))
    }

    fn locate_loan_end_offset(
        &self,
        game_db: &[u8],
        records: &[LocatedRecord],
        player: &Player,
        selected: Option<&ChainRecord>,
        clock: Date,
    ) -> Option<u64> {
        let (Some(current_club), Some(parent_club)) =
            (player.club_uid, selected.and_then(|record| record.club_uid))
        else {
            return None;
        };
        if current_club == parent_club {
            return None;
        }
        let current = records
            .iter()
            .filter(|entry| entry.record.club_uid == Some(current_club))
            .filter(|entry| entry.record.start.is_none_or(|start| start <= clock))
            .max_by_key(|entry| (entry.record.start.unwrap_or(clock), entry.at))?;
        if current.record.has_terms() {
            return None;
        }
        let (at, _, _) = self.locate_loan_block(game_db, current.at, clock)?;
        u64::try_from(at + self.layout.tail_end_offset).ok()
    }

    fn locate_loan_block(
        &self,
        game_db: &[u8],
        tag: i64,
        clock: Date,
    ) -> Option<(i64, Option<Date>, Date)> {
        let layout = self.layout;
        let first = tag - layout.tail_base_offset;
        if first + layout.tail_event_count_offset + 4 > game_db.len() as i64 {
            return None;
        }
        for count in 0..=layout.loan_block_max_event_count {
            let at = first - count * layout.tail_step_bytes;
            if at < 0 {
                return None;
            }
            if u32_at(game_db, at + layout.tail_event_count_offset) != Some(count as u32) {
                continue;
            }
            let raw_end = u32_at(game_db, at + layout.tail_end_offset)?;
            let end = date_at(game_db, at + layout.tail_end_offset);
            if end.is_none() && raw_end != u32::MAX {
                continue;
            }
            // The first complete block owns the tag, even if it is not a live loan.
            let end = end.filter(|end| *end >= clock)?;
            return (u32_at(game_db, at + layout.tail_e24_offset) == Some(u32::MAX)).then(|| {
                (
                    at,
                    date_at(game_db, at + layout.tail_printed_start_offset),
                    end,
                )
            });
        }
        None
    }
}

fn date_at(game_db: &[u8], at: i64) -> Option<Date> {
    decode_date(game_db, u64::try_from(at).ok()?)
}

fn select_contract(records: &[LocatedRecord], clock: Date, own_club: Option<u32>) -> Option<usize> {
    latest_started(records, clock, own_club, true)
        .or_else(|| latest_started(records, clock, own_club, false))
}

fn latest_started(
    records: &[LocatedRecord],
    clock: Date,
    own_club: Option<u32>,
    with_terms: bool,
) -> Option<usize> {
    // Use file order as the final tie-break, whichever direction the dates are compared.
    let started = || {
        records.iter().enumerate().filter_map(|(index, entry)| {
            let record = &entry.record;
            let start = record.start.filter(|start| *start <= clock)?;
            (record.has_terms() == with_terms).then_some((
                index,
                record,
                start,
                record.end.unwrap_or(start),
            ))
        })
    };
    let latest_key =
        |&(index, _, start, end): &(usize, &ChainRecord, Date, Date)| (start, end, Reverse(index));
    let Some(own_club) = own_club else {
        return started()
            .max_by_key(latest_key)
            .map(|(index, _, _, _)| index);
    };

    let running =
        || started().filter(|(_, record, _, _)| record.end.is_none_or(|end| end >= clock));
    if let Some((index, _, _, _)) = running()
        .filter(|(_, record, _, _)| record.club_uid == Some(own_club))
        .max_by_key(latest_key)
    {
        return Some(index);
    }

    // For a player away from their contracting club, the earliest running deal names the
    // club, then the newest deal at that club supplies the terms. Empty offers come last.
    let club = running()
        .min_by_key(|&(index, record, start, end)| {
            let empty_offer = record.has_terms()
                && record.wage == 0
                && record.end.is_none()
                && record.contract_type.is_none();
            (empty_offer, start, end, index)
        })
        .map(|(_, record, _, _)| record.club_uid);
    match club {
        Some(club) => running()
            .filter(|(_, record, _, _)| record.club_uid == club)
            .max_by_key(latest_key),
        None => started().max_by_key(latest_key),
    }
    .map(|(index, _, _, _)| index)
}
