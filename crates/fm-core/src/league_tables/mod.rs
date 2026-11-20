//! League tables, their stored blocks, and the fixture votes that name their competitions.

use std::time::Instant;

use crate::container::{Container, Result};
use crate::fixtures;
use crate::info::SaveInfo;
use crate::tables::TableRead;
use crate::ReadSession;

pub(crate) mod blocks;
mod export;
pub(crate) mod groups;

pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let info = session.info;
    let started = Instant::now();
    let calendar = session.calendar()?;
    let clubs = &session.clubs()?.index;
    let layout = fixtures::fixture_layouts_for(info)?.tables;
    let groups = groups::build(&calendar.table_blocks, &calendar.table.fixtures, layout);
    let rows = groups
        .iter()
        .map(|group| export::write_group(group, clubs, layout))
        .collect();
    Ok(TableRead {
        rows,
        summary: format!(
            "{} league tables from {} stored blocks in {:.1} ms",
            groups.len(),
            calendar.table_blocks.len(),
            started.elapsed().as_secs_f64() * 1000.0,
        ),
    })
}
