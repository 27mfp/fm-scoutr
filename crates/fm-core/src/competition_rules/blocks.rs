//! Frame-bounded reader for competition rules preambles in the calendar's span.

use crate::bytes::{byte_at, slice, starts_with, u32_at};
use crate::info::{Date, decode_date};
use crate::layouts::RulesPreambleLayout;
use crate::scan::for_each_match;

pub(crate) struct RulesBlock {
    pub span_offset: i64,
    pub promotion: Option<[u8; 4]>,
    pub tie_breaks: Vec<u8>,
    pub prize_money: Vec<u32>,
    pub rounds: Vec<Round>,
}

pub(crate) struct Round {
    pub number: u16,
    pub date: Date,
    pub match_count: u32,
    pub kind: u8,
    pub b5: u8,
}

pub(crate) struct RulesScan<'a> {
    layout: &'a RulesPreambleLayout,
    pub search_back_bytes: usize,
    considered_to: i64,
}

impl<'a> RulesScan<'a> {
    pub fn new(layout: &'a RulesPreambleLayout) -> Self {
        let longest_round =
            layout.round_record_bytes + layout.moved_match_max_per_round * layout.moved_match_bytes;
        let longest_block = layout.body_offset
            + 12
            + layout.tie_break_count_max
            + 4 * layout.prize_count_max
            + layout.round_count_max * longest_round
            - layout.promotion_quad_offset;
        Self {
            layout,
            search_back_bytes: longest_block as usize,
            considered_to: -1,
        }
    }

    pub fn collect(
        &mut self,
        window: &[u8],
        origin: i64,
        search_from: usize,
        final_window: bool,
        blocks: &mut Vec<RulesBlock>,
    ) {
        let layout = self.layout;
        for_each_match(
            window,
            layout.marker,
            search_from,
            window.len(),
            &mut |at| {
                let at = at as i64;
                let absolute = origin + at;
                if absolute <= self.considered_to || at + layout.promotion_quad_offset < 0 {
                    return true;
                }
                let Some(block) = read_block(window, at, absolute, layout, final_window) else {
                    return false;
                };
                self.considered_to = absolute;
                blocks.push(block);
                true
            },
        );
    }
}

fn read_block(
    window: &[u8],
    at: i64,
    span_offset: i64,
    layout: &RulesPreambleLayout,
    final_window: bool,
) -> Option<RulesBlock> {
    let quad = at + layout.promotion_quad_offset;
    let second = quad + layout.promotion_quad_bytes;
    let first = slice(window, quad, second)?;
    let copy = slice(window, second, second + layout.promotion_quad_bytes)?;
    let promotion = if first == copy {
        first.try_into().ok()
    } else {
        None
    };
    let mut block = RulesBlock {
        span_offset,
        promotion,
        tie_breaks: Vec::new(),
        prize_money: Vec::new(),
        rounds: Vec::new(),
    };

    let mut cursor = at + layout.body_offset;
    let count = i64::from(u32_at(window, cursor)?);
    if count > layout.tie_break_count_max {
        return Some(block);
    }
    cursor += 4;
    block.tie_breaks = slice(window, cursor, cursor + count)?.to_vec();
    cursor += count;

    let count = i64::from(u32_at(window, cursor)?);
    if count > layout.prize_count_max {
        return Some(block);
    }
    cursor += 4;
    block.prize_money = (0..count)
        .map(|index| u32_at(window, cursor + index * 4))
        .collect::<Option<_>>()?;
    cursor += count * 4;

    let count = i64::from(u32_at(window, cursor)?);
    if (1..=layout.round_count_max).contains(&count) {
        block.rounds = read_calendar(window, cursor + 4, count, layout, final_window)?;
    }
    Some(block)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RoundFormat {
    Base,
    Tagged,
    Indexed,
}

fn read_calendar(
    window: &[u8],
    body: i64,
    count: i64,
    layout: &RulesPreambleLayout,
    final_window: bool,
) -> Option<Vec<Round>> {
    let mut anchor = None;
    for delta in 0..layout.round_anchor_search_bytes {
        let at = body + delta;
        if at + 4 > window.len() as i64 {
            return None;
        }
        if decode_date(window, at as u64).is_some() {
            anchor = Some(at - layout.round_date_offset);
            break;
        }
    }
    let Some(at) = anchor else {
        return Some(Vec::new());
    };
    let base = walk_rounds(window, at, count, layout, RoundFormat::Base)?;
    if base.len() as i64 == count {
        return Some(base);
    }
    // Only a complete tagged calendar replaces the original prefix.
    for format in [RoundFormat::Tagged, RoundFormat::Indexed] {
        match walk_rounds(window, at, count, layout, format) {
            Some(rounds) if rounds.len() as i64 == count => return Some(rounds),
            None if !final_window => return None,
            _ => {}
        }
    }
    Some(base)
}

fn walk_rounds(
    window: &[u8],
    mut at: i64,
    count: i64,
    layout: &RulesPreambleLayout,
    format: RoundFormat,
) -> Option<Vec<Round>> {
    let mut rounds = Vec::with_capacity(count as usize);
    for index in 0..count {
        if index > 0 {
            at = skip_interstitials(window, at, layout, format != RoundFormat::Base)?;
        }
        if at + layout.round_record_bytes > window.len() as i64 {
            return None;
        }
        let Some(date) = decode_date(window, (at + layout.round_date_offset) as u64) else {
            break;
        };
        let kind = byte_at(window, at + layout.round_kind_offset)?;
        let match_count = u32_at(window, at + layout.round_match_count_offset)?;
        let valid = if format == RoundFormat::Indexed {
            i64::from(kind) == layout.round_indexed_kind_value
                && byte_at(window, at + layout.round_ordinal_offset) == Some(index as u8)
        } else {
            i64::from(match_count) <= layout.round_match_count_max
        };
        if !valid {
            break;
        }
        rounds.push(Round {
            number: u16::from(byte_at(window, at + layout.round_number_offset)?) + 1,
            date,
            match_count,
            kind,
            b5: byte_at(window, at + layout.round_b5_offset)?,
        });
        at += layout.round_record_bytes;
    }
    Some(rounds)
}

fn skip_interstitials(
    window: &[u8],
    mut at: i64,
    layout: &RulesPreambleLayout,
    allow_tagged: bool,
) -> Option<i64> {
    for _ in 0..layout.moved_match_max_per_round {
        if at + layout.moved_match_bytes > window.len() as i64 {
            return None;
        }
        let sentinel = byte_at(window, at + layout.moved_match_sentinel_offset)
            == Some(layout.moved_match_sentinel_value as u8);
        let tagged = allow_tagged
            && byte_at(window, at + layout.round_interstitial_tag_offset)
                == Some(layout.round_interstitial_tag_value as u8);
        if !(sentinel || tagged)
            || !starts_with(
                window,
                layout.moved_match_tail,
                at + layout.moved_match_tail_offset,
            )
        {
            break;
        }
        at += layout.moved_match_bytes;
    }
    Some(at)
}
