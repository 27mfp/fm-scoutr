//! Read the current season's per-player blocks from their unnamed span frame.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, starts_with, u32_at};
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::layouts::SeasonStatsLayout;
use crate::tables::TableRead;
use crate::tables::session::{ColumnValue, SeasonRow};

use super::{
    find_frame, layouts,
    lines::{LineWriter, SeasonPlayer},
};

const HEADER_PREFIX: &[u8] = b"\x03\x01tad.";

struct Record {
    key: u32,
    own: Vec<Option<i64>>,
    others: Vec<(u32, Vec<Option<i64>>)>,
}

pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let mut rows = Vec::new();
    let summary = visit_rows(session, None, |row| -> Result<()> {
        rows.push(row.json);
        Ok(())
    })?;
    Ok(TableRead { rows, summary })
}

pub(crate) fn visit_rows<E: From<Error>>(
    session: &ReadSession<'_>,
    limit: Option<usize>,
    mut write: impl FnMut(SeasonRow) -> std::result::Result<(), E>,
) -> std::result::Result<String, E> {
    let info = session.info;
    let container = session.container;
    let started = Instant::now();
    let (layout, _) = layouts(info)?;
    let mut header = HEADER_PREFIX.to_vec();
    header.extend_from_slice(&(layout.section_schema as u16).to_le_bytes());
    let (body, records) = find_frame(container, &header, "season statistics", |body| {
        walk(body, header.len() as i64, layout)
    })?;

    let mut players = HashMap::with_capacity(session.player_index()?.records.pindexes.len());
    session.visit_players(|_, player, window| {
        players.insert(window.pindex, SeasonPlayer::from(player));
        Ok(())
    })?;
    let writer = LineWriter::new(layout, &session.clubs()?.index);
    let mut keys = HashSet::new();
    let mut row_count = 0;
    let mut built = 0usize;
    'rows: for record in &records {
        if !keys.insert(record.key) {
            continue;
        }
        let Some(player) = record.key.checked_sub(1).and_then(|key| players.get(&key)) else {
            continue;
        };
        let own = (player.team_id, &record.own);
        let others = record
            .others
            .iter()
            .map(|(team, slots)| (Some(*team), slots));
        for (team, slots) in std::iter::once(own).chain(others) {
            for (kind, offset) in layout.slot_kinds.iter().zip(slots) {
                if let Some(offset) = *offset {
                    // Past the limit the row is already known to exist; building its line and its
                    // JSON is the cost this plan removes, so stop everything rather than keep
                    // formatting.
                    if limit.is_some_and(|max| built >= max) {
                        break 'rows;
                    }
                    let bytes = &body[offset as usize..(offset + layout.line_bytes) as usize];
                    let written = writer.row(player, team, kind, bytes, None);
                    write(SeasonRow {
                        json: written.json,
                        columns: [
                            ColumnValue::Integer(i64::from(player.uid)),
                            ColumnValue::integer(written.club_uid),
                            ColumnValue::Text(kind),
                            ColumnValue::integer(writer.minutes(bytes, player.goalkeeper)),
                        ],
                    })?;
                    row_count += 1;
                    built += 1;
                }
            }
        }
    }
    Ok(format!(
        "{} season statistics rows from {} player records in {:.1} ms",
        row_count,
        records.len(),
        started.elapsed().as_secs_f64() * 1000.0,
    ))
}

fn walk(body: &[u8], mut at: i64, layout: &SeasonStatsLayout) -> Result<Vec<Record>> {
    let mut records = Vec::new();
    let mut keys = HashSet::new();
    loop {
        match byte_at(body, at) {
            Some(0) => break,
            Some(1) => {}
            _ => return Err(invalid(format!("expected a record marker at byte {at}"))),
        }
        let key = u32_at(body, at + 1).ok_or_else(|| invalid("a record's key is truncated"))?;
        if layout.require_unique_keys && !keys.insert(key) {
            return Err(invalid("statistics records repeat a player key"));
        }
        at += 5 + layout.header_bytes;
        let own = read_slots(body, &mut at, layout.own_slots, layout)?;
        at += layout.block_bytes;
        let count = read_count(body, &mut at, layout.maximum_other_teams, "other teams")?;
        let mut others = Vec::with_capacity(count as usize);
        for _ in 0..count {
            at += layout.other_team_lead_bytes;
            let team = u32_at(body, at).ok_or_else(|| invalid("an other-team id is truncated"))?;
            at += 4;
            let slots = read_slots(body, &mut at, layout.other_team_slots, layout)?;
            others.push((team, slots));
        }

        let ratings = read_count(body, &mut at, layout.maximum_rating_items, "ratings")?;
        at += ratings * layout.rating_item_bytes;
        let form = i64::from(byte_at(body, at).ok_or_else(|| invalid("missing form list count"))?);
        if form > layout.maximum_form_entries {
            return Err(invalid(format!(
                "the form list at byte {at} has {form} entries"
            )));
        }
        at += 1 + form * layout.form_entry_bytes;
        records.push(Record { key, own, others });
    }
    if at + 1 + layout.footer_bytes != body.len() as i64 {
        return Err(invalid(
            "the record list and its footer do not end at the frame boundary",
        ));
    }
    Ok(records)
}

fn read_slots(
    body: &[u8],
    at: &mut i64,
    count: i64,
    layout: &SeasonStatsLayout,
) -> Result<Vec<Option<i64>>> {
    let mut slots = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if byte_at(body, *at) == Some(0) {
            slots.push(None);
            *at += 1;
        } else if *at + layout.line_bytes <= body.len() as i64
            && starts_with(body, layout.line_marker, *at)
        {
            slots.push(Some(*at));
            *at += layout.line_bytes;
        } else {
            return Err(invalid(format!(
                "the slot at byte {at} is neither absent nor a complete line"
            )));
        }
    }
    Ok(slots)
}

fn read_count(body: &[u8], at: &mut i64, max: i64, kind: &str) -> Result<i64> {
    let count = i64::from(
        u32_at(body, *at).ok_or_else(|| invalid(format!("missing {kind} count at byte {at}")))?,
    );
    if count > max {
        return Err(invalid(format!(
            "a record at byte {at} claims {count} {kind}"
        )));
    }
    *at += 4;
    Ok(count)
}

fn invalid(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("season statistics: {message}"))
}
