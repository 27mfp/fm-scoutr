//! One open save: the container, its identity, and the entry points to its tables.
//!
//! Opening a save means opening the container and reading its identity, in that order, every
//! time. This facade states that once: `open` returns both, and the table methods choose the
//! right session rules for the table being read. It also keeps `ReadSession::new` — which turns
//! the competition-rules decode on — out of the hands of the readers that want it off.

use std::path::Path;

use crate::container::{Container, Result};
use crate::info::SaveInfo;
use crate::names::CompetitionNames;
use crate::tables::session::ReadSession;
use crate::tables::{self, TableRead};

/// An open save file: a mapped container and the identity read from it.
pub struct SaveFile {
    container: Container,
    info: SaveInfo,
}

impl SaveFile {
    /// Map `path` and read its identity (game, build, database version, in-game date).
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let container = Container::open(path)?;
        let info = SaveInfo::read(&container)?;
        Ok(Self { container, info })
    }

    pub fn container(&self) -> &Container {
        &self.container
    }

    pub fn info(&self) -> &SaveInfo {
        &self.info
    }

    /// A read session over this save, with the competition-rules decode enabled.
    pub fn session(&self) -> ReadSession<'_> {
        ReadSession::new(&self.container, &self.info)
    }

    /// A read session that can resolve competition names from `names`.
    pub fn session_with_names<'a>(&'a self, names: &'a CompetitionNames) -> ReadSession<'a> {
        ReadSession::new(&self.container, &self.info).with_competition_names(names)
    }

    /// One table, or `None` when this build has no reader for it.
    pub fn table(&self, name: &str) -> Result<Option<TableRead>> {
        tables::read(&self.container, &self.info, name)
    }

    /// At most `limit` rows of one table.
    pub fn table_limited(&self, name: &str, limit: usize) -> Result<Option<TableRead>> {
        tables::read_limited(&self.container, &self.info, name, limit)
    }

    /// One table narrowed to `season` and at most `limit` rows.
    pub fn table_filtered(
        &self,
        name: &str,
        season: Option<u16>,
        limit: usize,
    ) -> Result<Option<TableRead>> {
        tables::read_filtered(&self.container, &self.info, name, season, limit)
    }

    /// The seasons the history table holds, for a picker.
    pub fn seasons(&self, name: &str) -> Result<Vec<u16>> {
        tables::seasons(&self.container, &self.info, name)
    }

    /// Active typed injuries (`kind == "typed"`, expected return date on or after `info.game_date`).
    pub fn active_injuries(&self) -> Result<TableRead> {
        crate::injuries::read_active_table(&self.container, &self.info)
    }
}
