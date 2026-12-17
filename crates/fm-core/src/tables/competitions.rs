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
    let started = Instant::now();
    let database_ids = resolved_database_ids(session, stages)?;
    let names = session.competition_names();
    let mut named = 0usize;
    let rows = stages
        .stages_by_competition
        .iter()
        .map(|(&id, stage_ids)| {
            let database_id = database_ids.get(&id).copied().flatten();
            let name =
                database_id.and_then(|database_id| names.and_then(|names| names.name(database_id)));
            if name.is_some() {
                named += 1;
            }
            competition_json(id, database_id, name, stage_ids)
        })
        .collect();
    let named_report = match names {
        Some(names) => format!(", {named} named from {} supplied names", names.len()),
        None => String::from(", no name map supplied"),
    };
    Ok(TableRead {
        rows,
        summary: format!(
            "{} competitions{named_report}, game_db {:.2} ms, stage index {:.2} ms, database ids \
             and rows {:.2} ms",
            stages.stages_by_competition.len(),
            game_db.elapsed_ms,
            stages.elapsed_ms,
            started.elapsed().as_secs_f64() * 1000.0,
        ),
    })
}

/// The database id of every competition the stage table names, with a database id two
/// competitions claim left off both of them: nothing says which of the two it belongs to, and a
/// wrong database id would name the wrong competition.
pub(super) fn resolved_database_ids(
    session: &ReadSession<'_>,
    stages: &crate::stages::StageIndex,
) -> Result<HashMap<u32, Option<u32>>> {
    let game_db = session.game_db()?;
    let layout = if session.info.game == "FM26" {
        &fm26::COMPETITION_ID_PAIRS
    } else {
        &fm27::COMPETITION_ID_PAIRS
    };
    let pairs = locate_database_ids(&game_db.bytes, layout);
    let mut claims = HashMap::<u32, usize>::new();
    for id in stages.stages_by_competition.keys() {
        if let Some(Some(database_id)) = pairs.get(id) {
            *claims.entry(*database_id).or_default() += 1;
        }
    }
    Ok(stages
        .stages_by_competition
        .keys()
        .map(|&id| {
            let database_id = pairs
                .get(&id)
                .copied()
                .flatten()
                .filter(|database_id| claims.get(database_id) == Some(&1));
            (id, database_id)
        })
        .collect())
}

/// The name of every competition the stage table names, by save-local competition id.
///
/// The stage rows carry the competition's name, so this is the lookup they share. It is None
/// when no name map was supplied, since without one every stage name is null anyway and the
/// id-pair pass that resolves them is never paid for.
pub(crate) fn names_by_competition(
    session: &ReadSession<'_>,
    stages: &crate::stages::StageIndex,
) -> Result<Option<HashMap<u32, String>>> {
    let Some(names) = session.competition_names() else {
        return Ok(None);
    };
    let database_ids = resolved_database_ids(session, stages)?;
    Ok(Some(
        database_ids
            .iter()
            .filter_map(|(&id, database_id)| {
                let name = names.name((*database_id)?)?;
                Some((id, name.to_string()))
            })
            .collect(),
    ))
}

fn competition_json(
    id: u32,
    database_id: Option<u32>,
    name: Option<&str>,
    stage_ids: &[u32],
) -> String {
    let mut out = String::with_capacity(72 + stage_ids.len() * 6);
    json::object(&mut out, |row| {
        row.number("id", id.into());
        row.optional_number("database_id", database_id.map(u64::from));
        row.optional_text("name", name);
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
