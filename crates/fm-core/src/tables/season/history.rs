//! Resolve archive lists only through the selectors of accepted person blocks.

use std::collections::HashSet;
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{u16_at, u32_at};
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::layouts::SeasonHistoryLayout;
use crate::players::PlayerWindow;
use crate::scan::MISSING_REFERENCE;
use crate::tables::TableRead;
use crate::tables::session::{ColumnValue, SeasonRow};

use super::{
    find_frame, layouts,
    lines::{ArchiveTag, LineWriter, SeasonPlayer},
};

const ARCHIVE_SECTION: &str = "player_stats_hist_dt";

struct Index {
    singles: Vec<u32>,
    lists: Vec<Vec<u32>>,
}

pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let mut rows = Vec::new();
    let summary = visit_rows(session, None, None, |row| -> Result<()> {
        rows.push(row.json);
        Ok(())
    })?;
    Ok(TableRead { rows, summary })
}

pub(crate) fn visit_rows<E: From<Error>>(
    session: &ReadSession<'_>,
    season: Option<u16>,
    limit: Option<usize>,
    mut write: impl FnMut(SeasonRow) -> std::result::Result<(), E>,
) -> std::result::Result<String, E> {
    let info = session.info;
    let container = session.container;
    let started = Instant::now();
    let (stats_layout, history_layout) = layouts(info)?;
    let (_, index) = find_frame(
        container,
        history_layout.index_header,
        "season history index",
        |body| read_index(body, history_layout),
    )?;
    let archive = container.section(ARCHIVE_SECTION)?;
    let units = validate_archive(&archive, &index, history_layout)?;

    let bytes = &session.game_db()?.bytes;
    let owners = owners(bytes, session, &index, history_layout)?;
    let writer = LineWriter::new(stats_layout, &session.clubs()?.index);
    let mut row_count = 0;
    let mut built = 0usize;
    let mut line = vec![0; stats_layout.line_bytes as usize];
    line[..2].copy_from_slice(stats_layout.line_marker);

    'rows: for (player, selector) in owners {
        for &offset in &index.lists[selector] {
            let offset = offset as usize;
            let unit = &units[offset..offset + history_layout.unit_bytes as usize];
            let team_id = u32_at(unit, 1).filter(|&value| value != MISSING_REFERENCE);
            let kind = history_layout.kind_names[unit[31] as usize];
            let season_year = u16_at(unit, 11).expect("validated archive unit");
            // A season the caller does not want is skipped here, before its line is built:
            // the line is what a whole-table read spends its time on.
            if season.is_some_and(|want| season_year != want) {
                continue;
            }
            // Past the limit the row is already known to exist; building its line and its JSON is
            // the cost this plan removes, so stop everything rather than keep formatting.
            if limit.is_some_and(|max| built >= max) {
                break 'rows;
            }
            let tag = ArchiveTag {
                season_year,
                competition_reference: u16_at(unit, 5).expect("validated archive unit"),
            };
            copy_statistics(unit, &mut line);
            let written = writer.row(&player, team_id, kind, &line, Some(tag));
            write(SeasonRow {
                json: written.json,
                columns: [
                    ColumnValue::Integer(i64::from(player.uid)),
                    ColumnValue::integer(written.club_uid),
                    ColumnValue::Integer(i64::from(season_year)),
                    ColumnValue::Text(kind),
                ],
            })?;
            row_count += 1;
            built += 1;
        }
    }
    Ok(format!(
        "{} season history rows from {} archive units in {:.1} ms",
        row_count,
        units.len() / history_layout.unit_bytes as usize,
        started.elapsed().as_secs_f64() * 1000.0,
    ))
}

/// The archive orders its leading fields differently from the current-format line.
fn copy_statistics(unit: &[u8], line: &mut [u8]) {
    line[2..6].copy_from_slice(&unit[13..17]);
    line[6..11].copy_from_slice(&unit[24..29]);
    line[11..14].copy_from_slice(&unit[17..20]);
    line[14] = unit[29];
    line[15..19].copy_from_slice(&unit[20..24]);
    line[19..139].copy_from_slice(&unit[32..152]);
}

fn owners(
    bytes: &[u8],
    session: &ReadSession<'_>,
    index: &Index,
    layout: &SeasonHistoryLayout,
) -> Result<Vec<(SeasonPlayer, usize)>> {
    let mut owners = Vec::new();
    let mut claimed = HashSet::new();
    session.visit_players(|_, player, window| {
        let Some(selector) = history_selector(bytes, window, layout) else {
            return Ok(());
        };
        let selector = selector as usize;
        let offsets = index.lists.get(selector).ok_or_else(|| {
            invalid(format!(
                "player {} has a selector outside the history index",
                player.uid
            ))
        })?;
        if offsets.is_empty() {
            return Ok(());
        }
        if !claimed.insert(selector) {
            return Err(invalid(format!(
                "several players claim nonempty history list {selector}"
            )));
        }
        owners.push((SeasonPlayer::from(player), selector));
        Ok(())
    })?;
    Ok(owners)
}

fn history_selector(
    bytes: &[u8],
    window: PlayerWindow,
    layout: &SeasonHistoryLayout,
) -> Option<u32> {
    let at = window.person_start? + layout.selector_offset_from_block_start;
    (window.start <= at && at + 4 <= window.end).then_some(())?;
    u32_at(bytes, at).filter(|&value| value != MISSING_REFERENCE)
}

fn validate_archive<'a>(
    archive: &'a [u8],
    index: &Index,
    layout: &SeasonHistoryLayout,
) -> Result<&'a [u8]> {
    let body = archive
        .strip_prefix(layout.archive_header)
        .ok_or_else(|| invalid("the archive header did not match"))?;
    let width = layout.unit_bytes as usize;
    let units = body.chunks_exact(width);
    if !units.remainder().is_empty() {
        return Err(invalid("the archive is not aligned to whole units"));
    }
    let unit_count = units.len();
    for unit in units {
        if unit[0] != 0 || unit[31] as usize >= layout.kind_names.len() {
            return Err(invalid("an archive unit has an unexpected marker or kind"));
        }
    }

    let mut referenced = vec![false; unit_count];
    for &offset in index.singles.iter().chain(index.lists.iter().flatten()) {
        let offset = offset as usize;
        if offset % width != 0 || offset >= body.len() {
            return Err(invalid(format!(
                "archive reference {offset} is unaligned or outside the archive"
            )));
        }
        let number = offset / width;
        if std::mem::replace(&mut referenced[number], true) {
            return Err(invalid(format!(
                "archive reference {offset} occurs more than once"
            )));
        }
    }
    Ok(body)
}

fn read_index(body: &[u8], layout: &SeasonHistoryLayout) -> Result<Index> {
    let mut words = Words {
        body,
        at: layout.index_header.len(),
    };
    let singles = words.counted()?.collect::<Vec<_>>();
    let count = words.count()?;
    let mut lists = Vec::with_capacity(count);
    for _ in 0..count {
        let mut previous = 0u32;
        let offsets = words
            .counted()?
            .map(|value| {
                let offset = value.wrapping_add(previous);
                previous = value;
                offset
            })
            .collect();
        lists.push(offsets);
    }
    // The free list participates in framing but does not give any player ownership.
    let _ = words.counted()?;
    if i64::from(words.word()?) != layout.unit_bytes {
        return Err(invalid(
            "the history index has an unexpected archive unit size",
        ));
    }
    if body.get(words.at..) != Some(layout.footer) {
        return Err(invalid("the history index footer does not end the frame"));
    }
    Ok(Index { singles, lists })
}

struct Words<'a> {
    body: &'a [u8],
    at: usize,
}

impl<'a> Words<'a> {
    fn word(&mut self) -> Result<u32> {
        let value = u32_at(self.body, self.at as i64)
            .ok_or_else(|| invalid("an index word runs past the frame"))?;
        self.at += 4;
        Ok(value)
    }

    fn count(&mut self) -> Result<usize> {
        let count = self.word()? as usize;
        if count > (self.body.len() - self.at) / 4 {
            return Err(invalid("an index count runs past the frame"));
        }
        Ok(count)
    }

    fn counted(&mut self) -> Result<impl Iterator<Item = u32> + 'a> {
        let count = self.count()?;
        let start = self.at;
        self.at += count * 4;
        Ok(self.body[start..self.at]
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().expect("4-byte index word"))))
    }
}

fn invalid(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("season history: {message}"))
}
