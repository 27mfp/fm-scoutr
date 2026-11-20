//! Locate and decode the league-table blocks that also frame fixture-cache records.

use crate::bytes::{byte_at, i16_at, slice, u16_at, u32_at};
use crate::container::{Error, Result};
use crate::layouts::LeagueTableLayout;
use crate::scan::for_each_match;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct Row {
    pub key: u32,
    pub played: u8,
    pub won: u8,
    pub drawn: u8,
    pub lost: u8,
    pub goals_for: u16,
    pub goals_against: u16,
    pub points: i16,
    flag: u8,
}

#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) struct BlockContent {
    pub team_id: u32,
    pub rounds_per_venue: Option<u16>,
    pub aggregates: [Row; 5],
    pub matches: Vec<Row>,
}

#[derive(Debug)]
pub(crate) struct Block {
    pub span_offset: i64,
    pub head: Vec<u8>,
    pub content: BlockContent,
}

pub(crate) struct TableScan<'a> {
    pub layout: &'a LeagueTableLayout,
    pub longest_block: i64,
    lowest_offset: i64,
}

impl<'a> TableScan<'a> {
    pub fn new(layout: &'a LeagueTableLayout) -> Result<Self> {
        if layout.key_offset != 0 || layout.aggregate_count != 5 {
            return Err(Error::Corrupt(
                "a league-table block needs five aggregate rows, with the key at the start of each row".into(),
            ));
        }
        let highest_rounds = layout.rounds_per_venue_range.1;
        let lowest_offset = layout.team_id_offset.min(layout.head_bytes_offset);
        Ok(Self {
            layout,
            lowest_offset,
            longest_block: layout.matches_offset + layout.row_bytes * 2 * highest_rounds
                - lowest_offset,
        })
    }

    pub fn collect(
        &self,
        window: &[u8],
        origin: i64,
        search_from: usize,
        considered_to: &mut i64,
        blocks: &mut Vec<Block>,
    ) {
        let layout = self.layout;
        let window_end = window.len() as i64;
        let key = layout.unplayed_key as u32;
        let key_bytes = key.to_le_bytes();
        for_each_match(window, &key_bytes, search_from, window.len(), &mut |at| {
            let head = at as i64;
            if head + self.lowest_offset < 0
                || !(1..layout.aggregate_count)
                    .all(|step| u32_at(window, head + layout.row_bytes * step) == Some(key))
            {
                return true;
            }
            if head + layout.matches_offset > window_end {
                return false;
            }
            let rounds = self.match_rounds(window, head);
            if let Some(Some(rounds)) = rounds
                && head + layout.matches_offset + layout.row_bytes * 2 * i64::from(rounds)
                    > window_end
            {
                // Resume at this candidate next frame. Moving the high-water mark now
                // could hide a block that crosses the window boundary.
                return false;
            }
            let absolute = origin + head;
            if absolute <= *considered_to {
                return true;
            }
            *considered_to = absolute;
            if let Some(rounds) = rounds
                && let Some(block) = self.read_block(window, head, absolute, rounds)
            {
                blocks.push(block);
            }
            true
        });
    }

    /// None means an invalid flag or count. Some(None) is a block without match rows.
    fn match_rounds(&self, window: &[u8], head: i64) -> Option<Option<u16>> {
        let layout = self.layout;
        let flag = layout
            .match_rows_flag_offset
            .map_or(Some(1), |at| byte_at(window, head + at))?;
        match flag {
            0 => Some(None),
            1 => {
                let rounds = u16_at(window, head + layout.rounds_per_venue_offset)?;
                let (low, high) = layout.rounds_per_venue_range;
                (low..=high)
                    .contains(&i64::from(rounds))
                    .then_some(Some(rounds))
            }
            _ => None,
        }
    }

    fn read_block(
        &self,
        window: &[u8],
        head: i64,
        span_offset: i64,
        rounds: Option<u16>,
    ) -> Option<Block> {
        let layout = self.layout;
        let mut aggregates = [Row::default(); 5];
        for (step, aggregate) in aggregates.iter_mut().enumerate() {
            let at = head + layout.row_bytes * step as i64;
            let row = read_row(window, at, layout)?;
            let played = u16::from(row.played);
            let outcomes = u16::from(row.won) + u16::from(row.drawn) + u16::from(row.lost);
            if byte_at(window, at + layout.played_copy_offset) != Some(row.played)
                || outcomes > played
                || (!layout.results_may_fall_short_of_played && played != outcomes)
            {
                return None;
            }
            *aggregate = row;
        }
        let [total, home, away, first, second] = aggregates.map(|row| u16::from(row.played));
        if total == 0 || home + away != total || first + second != total {
            return None;
        }
        let matches = (0..2 * i64::from(rounds.unwrap_or(0)))
            .map(|step| {
                read_row(
                    window,
                    head + layout.matches_offset + step * layout.row_bytes,
                    layout,
                )
            })
            .collect::<Option<_>>()?;
        let head_start = head + layout.head_bytes_offset;
        Some(Block {
            span_offset,
            head: slice(window, head_start, head_start + layout.head_bytes_count)?.to_vec(),
            content: BlockContent {
                team_id: u32_at(window, head + layout.team_id_offset)?,
                rounds_per_venue: rounds,
                aggregates,
                matches,
            },
        })
    }
}

fn read_row(window: &[u8], at: i64, layout: &LeagueTableLayout) -> Option<Row> {
    Some(Row {
        key: u32_at(window, at + layout.key_offset)?,
        played: byte_at(window, at + layout.played_offset)?,
        won: byte_at(window, at + layout.won_offset)?,
        drawn: byte_at(window, at + layout.drawn_offset)?,
        lost: byte_at(window, at + layout.lost_offset)?,
        goals_for: u16_at(window, at + layout.goals_for_offset)?,
        goals_against: u16_at(window, at + layout.goals_against_offset)?,
        points: i16_at(window, at + layout.points_offset)?,
        flag: byte_at(window, at + layout.flag_offset)?,
    })
}
