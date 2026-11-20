//! Join competition IDs from stages to the editor database IDs stored in the save.

use std::collections::HashMap;
use std::fmt::Write;
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, u32_at};
use crate::container::Result;
use crate::json;
use crate::layouts::{CompetitionIdPairLayout, fm26, fm27};
use crate::scan::for_each_match;
use crate::tables::TableRead;

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let stages = session.stages()?;
    let game_db = session.game_db()?;
    let layout = if session.info.game == "FM26" {
        &fm26::COMPETITION_ID_PAIRS
    } else {
        &fm27::COMPETITION_ID_PAIRS
    };
    let started = Instant::now();
    let pairs = locate_database_ids(&game_db.bytes, layout);
    let mut claims = HashMap::<u32, usize>::new();
    for id in stages.stages_by_competition.keys() {
        if let Some(Some(database_id)) = pairs.get(id) {
            *claims.entry(*database_id).or_default() += 1;
        }
    }
    let rows = stages
        .stages_by_competition
        .iter()
        .map(|(&id, stage_ids)| {
            let database_id = pairs
                .get(&id)
                .copied()
                .flatten()
                .filter(|id| claims.get(id) == Some(&1));
            competition_json(id, database_id, stage_ids)
        })
        .collect();
    Ok(TableRead {
        rows,
        summary: format!(
            "{} competitions, game_db {:.2} ms, stage index {:.2} ms, database ids and rows {:.2} ms",
            stages.stages_by_competition.len(),
            game_db.elapsed_ms,
            stages.elapsed_ms,
            started.elapsed().as_secs_f64() * 1000.0,
        ),
    })
}

fn competition_json(id: u32, database_id: Option<u32>, stage_ids: &[u32]) -> String {
    let mut out = String::with_capacity(72 + stage_ids.len() * 6);
    json::object(&mut out, |row| {
        row.number("id", id.into());
        row.optional_number("database_id", database_id.map(u64::from));
        row.null("name");
        row.array("stage_ids", stage_ids, |out, id| {
            write!(out, "{id}").expect("writing to a String");
        });
    });
    out
}

fn locate_database_ids(buf: &[u8], layout: &CompetitionIdPairLayout) -> HashMap<u32, Option<u32>> {
    let mut pairs = HashMap::new();
    for_each_match(buf, layout.marker, 0, buf.len(), &mut |at| {
        let start = at as i64 + layout.record_offset_from_marker;
        if let Some((entity, database)) = decode_pair(buf, start, layout) {
            // Once a conflict has been seen, repeated copies cannot restore the mapping.
            pairs
                .entry(entity)
                .and_modify(|id| {
                    if *id != Some(database) {
                        *id = None;
                    }
                })
                .or_insert(Some(database));
        }
        true
    });
    pairs
}

fn decode_pair(buf: &[u8], start: i64, layout: &CompetitionIdPairLayout) -> Option<(u32, u32)> {
    let entity = u32_at(buf, start + layout.entity_id_offset)?;
    let database = u32_at(buf, start + layout.database_id_offset)?;
    let copy = u32_at(buf, start + layout.database_id_copy_offset)?;
    let (entity_min, entity_max) = layout.entity_id_range;
    let (database_min, database_max) = layout.database_id_range;
    if database != copy
        || !(entity_min..=entity_max).contains(&i64::from(entity))
        || !(database_min..=database_max).contains(&i64::from(database))
        || layout
            .constant_bytes
            .iter()
            .any(|&(offset, value)| byte_at(buf, start + offset).map(i64::from) != Some(value))
    {
        return None;
    }
    Some((entity, database))
}
