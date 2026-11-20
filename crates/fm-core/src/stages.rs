//! Locate the stage table and share its competition joins with other readers.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, u32_at};
use crate::container::{Error, Result};
use crate::json;
use crate::layouts::StageTableLayout;
use crate::scan::MISSING_REFERENCE;
use crate::tables::TableRead;

/// One stage row's fields the calendar joins through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StageInfo {
    pub competition_id: Option<u32>,
    pub round_code: Option<u32>,
}

/// Every stage row, keyed by stage id: the one lookup a fixture's competition is reached by.
pub(crate) struct StageIndex {
    pub stage_by_id: HashMap<u32, StageInfo>,
    pub gaps: u64,
    pub elapsed_ms: f64,
    pub stages_by_competition: BTreeMap<u32, Vec<u32>>,
    rows: Vec<StageRow>,
}

/// Whether a stage row starts at `row_offset`: the id stored twice, in range, after a zero byte,
/// and stating either the id before it or the missing reference.
fn stage_row_decodes(
    game_db: &[u8],
    row_offset: i64,
    layout: &StageTableLayout,
    buffer_length: i64,
) -> bool {
    if row_offset < 0 || row_offset + layout.row_bytes > buffer_length {
        return false;
    }
    let (Some(previous), Some(stage_id), Some(stage_id_copy), Some(zero)) = (
        u32_at(game_db, row_offset + layout.previous_stage_id_offset),
        u32_at(game_db, row_offset + layout.stage_id_offset),
        u32_at(game_db, row_offset + layout.stage_id_copy_offset),
        byte_at(game_db, row_offset + layout.zero_byte_offset),
    ) else {
        return false;
    };
    if zero != 0 || stage_id_copy != stage_id {
        return false;
    }
    let (lowest, highest) = layout.stage_id_exclusive_range;
    if !(lowest < i64::from(stage_id) && i64::from(stage_id) < highest) {
        return false;
    }
    previous == MISSING_REFERENCE || (stage_id > 0 && previous == stage_id - 1)
}

fn stage_chain_starts_here(
    game_db: &[u8],
    row_offset: i64,
    layout: &StageTableLayout,
    buffer_length: i64,
) -> bool {
    (0..layout.chain_rows).all(|step| {
        stage_row_decodes(
            game_db,
            row_offset + step * layout.row_bytes,
            layout,
            buffer_length,
        )
    })
}

/// How many rows of the chain from here hold the id one above the row before.
///
/// A chain can also decode one byte out of step with the real rows: both copies of the id shift
/// together, so every id reads as the real one times 256 and still passes. Real stage ids step
/// up by one, so the chain that does is the table.
fn stage_chain_id_steps(game_db: &[u8], row_offset: i64, layout: &StageTableLayout) -> usize {
    let mut steps = 0;
    let mut previous = None;
    for step in 0..layout.chain_rows {
        let stage_id = u32_at(
            game_db,
            row_offset + step * layout.row_bytes + layout.stage_id_offset,
        );
        if let (Some(earlier), Some(later)) = (previous, stage_id)
            && later == earlier + 1
        {
            steps += 1;
        }
        previous = stage_id;
    }
    steps
}

/// The offset of the table's first row, or None when no chain of rows is found.
///
/// The search covers the last `search_bytes` of the section, doubling the window when no chain
/// starts there, so a table sitting at the end of the section costs only the first window. Each
/// doubling searches only the stretch it adds, so no offset is tried twice.
fn find_stage_table_start(game_db: &[u8], layout: &StageTableLayout) -> Option<i64> {
    let buffer_length = game_db.len() as i64;
    let mut searched_from = buffer_length;
    let mut window_bytes = layout.search_bytes;
    while searched_from > 0 {
        let window_start = (buffer_length - window_bytes).max(0);
        if let Some(table_start) =
            find_stage_table_start_between(game_db, layout, window_start, searched_from)
        {
            return Some(table_start);
        }
        if let Some(maximum) = layout.max_search_bytes
            && window_bytes >= maximum
        {
            return None;
        }
        searched_from = window_start;
        window_bytes *= 2;
        if let Some(maximum) = layout.max_search_bytes {
            window_bytes = window_bytes.min(maximum);
        }
    }
    None
}

fn find_stage_table_start_between(
    game_db: &[u8],
    layout: &StageTableLayout,
    first_candidate: i64,
    candidates_end: i64,
) -> Option<i64> {
    let buffer_length = game_db.len() as i64;
    let row_bytes = layout.row_bytes;
    let mut candidate = first_candidate;
    let last_candidate = candidates_end.min(buffer_length - row_bytes + 1);
    while candidate < last_candidate {
        // The zero byte rules out all but one candidate in 256 before anything else is read.
        if byte_at(game_db, candidate + layout.zero_byte_offset) == Some(0)
            && stage_row_decodes(game_db, candidate, layout, buffer_length)
            && stage_chain_starts_here(game_db, candidate, layout, buffer_length)
        {
            let chains: Vec<i64> = (candidate..(candidate + row_bytes).min(buffer_length))
                .filter(|offset| stage_chain_starts_here(game_db, *offset, layout, buffer_length))
                .collect();
            let mut table_start = *chains.iter().max_by_key(|offset| {
                (
                    stage_chain_id_steps(game_db, **offset, layout),
                    // Ties keep the earlier chain, as the reference's `max` does.
                    std::cmp::Reverse(**offset),
                )
            })?;
            while stage_row_decodes(game_db, table_start - row_bytes, layout, buffer_length) {
                table_start -= row_bytes;
            }
            return Some(table_start);
        }
        candidate += 1;
    }
    None
}

struct StageRow {
    id: u32,
    info: StageInfo,
    group_id: Option<u32>,
    previous_stage_id: Option<u32>,
    s25: u32,
    s29: u32,
}

impl StageRow {
    fn decode(game_db: &[u8], offset: i64, layout: &StageTableLayout) -> Self {
        // The walker only visits complete rows of the registered layout.
        let word = |field| u32_at(game_db, offset + field).expect("field inside a stage row");
        let reference = |field| {
            let value = word(field);
            (value != MISSING_REFERENCE).then_some(value)
        };
        Self {
            id: word(layout.stage_id_offset),
            info: StageInfo {
                competition_id: reference(layout.competition_id_offset)
                    .filter(|id| i64::from(*id) < layout.competition_id_limit),
                round_code: reference(layout.round_offset),
            },
            group_id: reference(layout.group_id_offset),
            previous_stage_id: reference(layout.previous_stage_id_offset),
            s25: word(layout.unknown_s25_offset),
            s29: word(layout.unknown_s29_offset),
        }
    }

    fn json_line(&self, competition_name: Option<&str>) -> String {
        let mut out = String::with_capacity(192);
        let round = self.info.round_code;
        json::object(&mut out, |row| {
            row.number("id", self.id.into());
            row.optional_number("competition_id", self.info.competition_id.map(u64::from));
            row.optional_text("competition_name", competition_name);
            row.optional_number("group_id", self.group_id.map(u64::from));
            row.optional_text("round", round.map(round_label));
            row.optional_number("round_code", round.map(u64::from));
            row.optional_number("previous_stage_id", self.previous_stage_id.map(u64::from));
            row.object("unknown", |unknown| {
                unknown.number("s25", self.s25.into());
                unknown.number("s29", self.s29.into());
            });
        });
        out
    }
}

/// Step through the stage table from its first row, resynchronising over anything that is not
/// one. The gaps are counted because a table full of them is a table this reader is guessing
/// its way through, and that is worth reporting rather than hiding.
fn walk_stage_rows(
    game_db: &[u8],
    table_start: i64,
    layout: &StageTableLayout,
) -> (Vec<StageRow>, u64) {
    let buffer_length = game_db.len() as i64;
    let row_bytes = layout.row_bytes;
    let mut rows = Vec::new();
    let mut gaps = 0u64;
    let mut row_offset = table_start;
    while row_offset + row_bytes <= buffer_length {
        if stage_row_decodes(game_db, row_offset, layout, buffer_length) {
            rows.push(StageRow::decode(game_db, row_offset, layout));
            row_offset += row_bytes;
            continue;
        }
        let furthest = (row_offset + layout.resynchronisation_bytes).min(buffer_length - row_bytes);
        let mut resynchronised = -1;
        let mut candidate = row_offset + 1;
        while candidate <= furthest {
            if byte_at(game_db, candidate + layout.zero_byte_offset) == Some(0)
                && stage_row_decodes(game_db, candidate, layout, buffer_length)
            {
                resynchronised = candidate;
                break;
            }
            candidate += 1;
        }
        if resynchronised < 0 {
            break;
        }
        gaps += 1;
        row_offset = resynchronised;
    }
    (rows, gaps)
}

/// Walk the stage table and build the lookup a fixture's competition is reached by.
///
/// A repeated stage id would merge two stages' competitions, so it is an error rather than a
/// count: whichever row came last would claim the other's fixtures.
pub(crate) fn read_stage_index(game_db: &[u8], layout: &StageTableLayout) -> Result<StageIndex> {
    let started = Instant::now();
    let Some(table_start) = find_stage_table_start(game_db, layout) else {
        return Err(Error::Corrupt(
            "game_db: no stage table was found in its last stretch".into(),
        ));
    };
    let (rows, gaps) = walk_stage_rows(game_db, table_start, layout);
    let mut stage_by_id = HashMap::with_capacity(rows.len());
    let mut stages_by_competition: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for row in &rows {
        if stage_by_id.insert(row.id, row.info).is_some() {
            return Err(Error::Corrupt(format!(
                "game_db: stage id {} appears in two stage rows",
                row.id,
            )));
        }
        if let Some(id) = row.info.competition_id {
            stages_by_competition.entry(id).or_default().push(row.id);
        }
    }
    Ok(StageIndex {
        stage_by_id,
        gaps,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        stages_by_competition,
        rows,
    })
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let stages = session.stages()?;
    // A stage's name comes out of the competition table's own resolution, so a build that
    // mis-paired ids with database ids names every stage wrongly and raises nothing here.
    let names = crate::competitions::names_by_competition(session, stages)?;
    Ok(TableRead {
        rows: stages
            .rows
            .iter()
            .map(|row| {
                row.json_line(row.info.competition_id.and_then(|id| {
                    names
                        .as_ref()
                        .and_then(|names| names.get(&id))
                        .map(String::as_str)
                }))
            })
            .collect(),
        summary: format!(
            "{} stages ({} gaps), game_db {:.2} ms, stage index {:.2} ms",
            stages.rows.len(),
            stages.gaps,
            session.game_db()?.elapsed_ms,
            stages.elapsed_ms,
        ),
    })
}

/// The reference names only the round codes a displayed label was matched to; every other code
/// keeps its raw number and reads as unknown rather than having a meaning carried across from a
/// neighbouring code, because a wrong name is silently wrong while a raw number is plainly
/// incomplete.
pub(crate) fn round_label(code: u32) -> &'static str {
    match code {
        7 => "third_round",
        8 => "fourth_round",
        16 => "quarter_final",
        17 => "semi_final",
        19 => "final",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests;
