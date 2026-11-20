//! Locate stage results and match summaries before they are joined to the calendar.

use std::collections::HashMap;

use crate::container::Result;
use crate::info::Date;
use crate::layouts::{MatchSummaryLayout, StageResultLayout};
use crate::scan::{MISSING_REFERENCE, for_each_match};

use crate::stages::StageInfo;

use super::{byte_at, date_key, game_date, slice_at, u32_at};

/// One stage-keyed result record as stored.
///
/// The date is decoded where the record is found because the locator has to decode it anyway to
/// accept the record. `r22` is the first of the five unidentified bytes after the score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RawStageResult {
    pub(super) date: Date,
    pub(super) stage_id: u32,
    pub(super) home_team_id: u32,
    pub(super) away_team_id: u32,
    pub(super) home_goals: u8,
    pub(super) away_goals: u8,
    pub(super) r22: u8,
}

/// Everything the result scan needs from a layout, derived once.
pub(super) struct ResultScan<'a> {
    pub(super) layout: &'a StageResultLayout,
    sentinel: [u8; 2],
    /// The zero byte's offset from the sentinel that starts a match, so no single pattern needs
    /// to span the fields between them.
    zero_offset_from_match: i64,
    lead_byte_value: u8,
}

impl<'a> ResultScan<'a> {
    pub(super) fn new(layout: &'a StageResultLayout) -> Result<Self> {
        Ok(ResultScan {
            layout,
            sentinel: (layout.sentinel_value as u16).to_le_bytes(),
            zero_offset_from_match: layout.zero_byte_offset - layout.sentinel_offset,
            lead_byte_value: layout.lead_byte_value as u8,
        })
    }
}

/// Every structurally sound result record in one window, in file order, and the candidates
/// judged.
///
/// Only what a record says by itself is checked here: the span pass runs before the calendar
/// and the stage table exist, so whether a record could name a match is decided afterwards, by
/// the one predicate both this route and the sections' route are judged by.
pub(super) fn collect_results(
    window: &[u8],
    origin: i64,
    search_from: usize,
    scan: &ResultScan<'_>,
    considered_to: &mut i64,
    results: &mut Vec<RawStageResult>,
) -> u64 {
    let layout = scan.layout;
    let window_length = window.len() as i64;
    let record_bytes = layout.record_bytes;
    let goals_maximum = layout.goals_maximum as u8;
    let (lowest_team_id, highest_team_id) = layout.team_id_range;
    let mut candidates = 0u64;
    for_each_match(
        window,
        &scan.sentinel,
        search_from,
        window.len(),
        &mut |at| {
            let match_start = at as i64;
            if byte_at(window, match_start + scan.zero_offset_from_match) != Some(0) {
                return true;
            }
            let record_start = match_start - layout.sentinel_offset;
            if record_start < 0 || record_start + record_bytes > window_length {
                return true;
            }
            let absolute = origin + record_start;
            if absolute <= *considered_to {
                return true;
            }
            *considered_to = absolute;
            candidates += 1;
            if byte_at(window, record_start + layout.lead_byte_offset) != Some(scan.lead_byte_value)
            {
                return true;
            }
            let (Some(home_team_id), Some(away_team_id)) = (
                u32_at(window, record_start + layout.home_team_id_offset),
                u32_at(window, record_start + layout.away_team_id_offset),
            ) else {
                return true;
            };
            if !(lowest_team_id..=highest_team_id).contains(&i64::from(home_team_id))
                || !(lowest_team_id..=highest_team_id).contains(&i64::from(away_team_id))
            {
                return true;
            }
            let (Some(home_goals), Some(away_goals)) = (
                byte_at(window, record_start + layout.home_goals_offset),
                byte_at(window, record_start + layout.away_goals_offset),
            ) else {
                return true;
            };
            if home_goals > goals_maximum || away_goals > goals_maximum {
                return true;
            }
            let Some(date) = game_date(window, record_start + layout.date_offset) else {
                return true;
            };
            let (Some(stage_id), Some(r22)) = (
                u32_at(window, record_start + layout.stage_id_offset),
                byte_at(window, record_start + layout.r22_offset),
            ) else {
                return true;
            };
            results.push(RawStageResult {
                date,
                stage_id,
                home_team_id,
                away_team_id,
                home_goals,
                away_goals,
                r22,
            });
            true
        },
    );
    candidates
}

/// The result records one section yielded, and the candidates the locator judged.
pub(super) struct LocatedResults {
    pub(super) results: Vec<RawStageResult>,
    pub(super) candidates: u64,
}

/// Whether a record could name a match this calendar holds: the one acceptance rule both the
/// span's records and the sections' records are judged by.
///
/// Both tests need a reader that has already run: the stage table for the ids, and the calendar
/// for the dates it covers.
pub(super) fn result_in_scope(
    result: &RawStageResult,
    stage_ids: &HashMap<u32, StageInfo>,
    earliest: Date,
    latest: Date,
) -> bool {
    earliest <= result.date && result.date <= latest && stage_ids.contains_key(&result.stage_id)
}

/// Every in-scope result record in one section's bytes.
pub(super) fn locate_stage_results(
    section: &[u8],
    layout: &StageResultLayout,
    stage_ids: &HashMap<u32, StageInfo>,
    earliest: Date,
    latest: Date,
) -> Result<LocatedResults> {
    let scan = ResultScan::new(layout)?;
    let mut found = Vec::new();
    let mut considered_to = -1;
    let candidates = collect_results(section, 0, 0, &scan, &mut considered_to, &mut found);
    found.retain(|result| result_in_scope(result, stage_ids, earliest, latest));
    Ok(LocatedResults {
        results: found,
        candidates,
    })
}

/// Both goals of one match, as the sources that carry a score state them.
pub(super) type ScorePair = (u8, u8);

/// The key a summary row is joined by: the date, the competition and both teams.
pub(super) type SummaryKey = (u32, u32, u32, u32);

/// Scores from complete owned match summaries, and what the locator counted.
pub(super) struct SummaryScores {
    pub(super) scores: HashMap<SummaryKey, Option<ScorePair>>,
    pub(super) lists_found: usize,
    pub(super) lists_decoded: usize,
    pub(super) records: usize,
    pub(super) invalid_scores: usize,
}

/// Whether a summary header at `at` is structurally sound: its two uid words agree and are
/// neither zero nor the missing reference, and its trailing word holds a value a real header
/// stores.
pub(super) fn summary_header_is_sound(
    game_db: &[u8],
    at: i64,
    layout: &MatchSummaryLayout,
) -> bool {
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

/// One summary object's rows and the offset after it, or None when its grammar does not close.
pub(super) fn walk_summary_object(
    game_db: &[u8],
    at: i64,
    count: u32,
    layout: &MatchSummaryLayout,
) -> Option<(Vec<(SummaryKey, ScorePair)>, i64)> {
    let end = game_db.len() as i64;
    let mut offset = at + layout.header_bytes;
    if i64::from(count) > (end - offset) / layout.record_bytes {
        return None;
    }
    let mut rows = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if byte_at(game_db, offset + layout.lead_byte_offset) != Some(layout.lead_byte_value as u8)
        {
            return None;
        }
        let date = game_date(game_db, offset + layout.date_offset)?;
        let competition = u32_at(game_db, offset + layout.competition_id_offset)?;
        let home = u32_at(game_db, offset + layout.home_team_id_offset)?;
        let away = u32_at(game_db, offset + layout.away_team_id_offset)?;
        let score = (
            byte_at(game_db, offset + layout.home_goals_offset)?,
            byte_at(game_db, offset + layout.away_goals_offset)?,
        );
        rows.push(((date_key(date), competition, home, away), score));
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
    if slice_at(game_db, offset, 4) != Some(layout.null_date_bytes)
        && game_date(game_db, offset).is_none()
    {
        return None;
    }
    Some((rows, offset + 4))
}

/// Whether the bytes a summary header states hold the values a real header holds.
///
/// The pattern the reference matches is the run from the lowest constrained offset to the
/// highest, so this checks the same run with the same classes and lets every other byte be
/// anything. The kind byte is the lowest constrained offset in every summary layout this crate
/// carries, which is why the search can scan for it alone.
fn summary_header_constraints(
    game_db: &[u8],
    at: i64,
    layout: &MatchSummaryLayout,
    first: i64,
    last: i64,
) -> bool {
    let (lowest_ability, highest_ability) = layout.ability_range;
    let (lowest_attribute, highest_attribute) = layout.attributes_range;
    for offset in first..=last {
        let Some(byte) = byte_at(game_db, at + offset) else {
            return false;
        };
        let expected = if offset == layout.kind_offset {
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
        if !expected {
            return false;
        }
    }
    true
}

/// The first `needle` byte at or after `from`.
fn find_byte(buf: &[u8], needle: u8, from: usize) -> Option<usize> {
    let from = from.min(buf.len());
    buf[from..]
        .iter()
        .position(|byte| *byte == needle)
        .map(|at| from + at)
}

/// The scores every complete owned summary states.
///
/// A goal outside the layout's ceiling poisons that exact match key, as does any conflicting
/// duplicate: a key two sources disagree about is evidence that the value is not settled, so it
/// can never enrich a fixture.
pub(super) fn locate_match_summary_scores(
    game_db: &[u8],
    layout: &MatchSummaryLayout,
) -> SummaryScores {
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
    let goals_maximum = layout.goals_maximum as u8;
    let mut scores: HashMap<SummaryKey, Option<ScorePair>> = HashMap::new();
    let mut found = 0usize;
    let mut decoded = 0usize;
    let mut records = 0usize;
    let mut invalid = 0usize;
    let mut start = 0usize;
    while let Some(hit) = find_byte(game_db, layout.kind_value as u8, start) {
        start = hit + 1;
        let at = hit as i64 - first;
        if at < 0 || at + layout.header_bytes > game_db.len() as i64 {
            continue;
        }
        if !summary_header_constraints(game_db, at, layout, first, last)
            || !summary_header_is_sound(game_db, at, layout)
        {
            continue;
        }
        let Some(count) = byte_at(game_db, at + layout.count_offset) else {
            continue;
        };
        let walked = walk_summary_object(game_db, at, u32::from(count), layout);
        found += 1;
        let Some((rows, after)) = walked else {
            continue;
        };
        decoded += 1;
        records += rows.len();
        for (key, pair) in rows {
            if pair.0.max(pair.1) > goals_maximum {
                invalid += 1;
                scores.insert(key, None);
            } else {
                match scores.get(&key) {
                    None => {
                        scores.insert(key, Some(pair));
                    }
                    Some(existing) if *existing != Some(pair) => {
                        scores.insert(key, None);
                    }
                    Some(_) => {}
                }
            }
        }
        start = after as usize;
    }
    SummaryScores {
        scores,
        lists_found: found,
        lists_decoded: decoded,
        records,
        invalid_scores: invalid,
    }
}
