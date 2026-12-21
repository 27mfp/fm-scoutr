//! Append-only SQLite snapshots of saves, with indexed table keys and name search.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

mod chat;
mod compare;
pub mod custom_presets;
pub mod filters;
mod ingest;
pub mod newgen;
pub mod notes;
mod players;
mod prune;
pub mod saved_filters;
mod schema;
pub mod shortlist;
mod table_writer;
mod views;

pub use chat::{Conversation, ConversationSummary};
/// A reader list read for an edit: missing is empty, but a file that exists and does not parse is
/// an error, so writing the edit back cannot replace a damaged or newer file with an empty one.
fn read_list<T: serde::de::DeserializeOwned + Default>(
    path: &std::path::Path,
) -> std::result::Result<T, String> {
    let contents = match std::fs::read(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    // An empty file holds no entries yet, as a missing one does; only text that is there and
    // does not parse is refused.
    if contents.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(&contents).map_err(|error| {
        format!(
            "{} does not parse ({error}); fix or move it before editing it here",
            path.display()
        )
    })
}

pub use compare::{ABSENT, Change, FieldChange, RowDiff, SnapshotDiff, TableDiff};
pub use ingest::Progress;
pub use players::{PlayerProgressionPoint, PlayerRow};
pub use views::{CLUB_HEADERS, CatalogRow, CatalogTable, STAFF_HEADERS, View};

const MAX_ROW_BYTES: usize = 64 * 1024 * 1024;
const DICTIONARY_BYTES: usize = 32 * 1024;

/// The snapshot columns, in the order [`snapshot_row`] reads them.
const SNAPSHOT_COLUMNS: &str =
    "id, source, save_name, game, build, game_date, size_bytes, imported_at";

fn snapshot_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Snapshot> {
    Ok(Snapshot {
        id: row.get(0)?,
        source: row.get(1)?,
        save_name: row.get(2)?,
        game: row.get(3)?,
        build: row.get(4)?,
        game_date: row.get(5)?,
        size_bytes: row.get(6)?,
        imported_at: row.get(7)?,
    })
}

pub struct Catalog {
    connection: Connection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub id: i64,
    pub source: String,
    pub save_name: String,
    pub game: String,
    pub build: String,
    pub game_date: Option<String>,
    pub size_bytes: i64,
    pub imported_at: String,
}

#[derive(Debug)]
pub struct SearchResult {
    pub kind: String,
    pub uid: i64,
    pub name: String,
}

#[derive(Debug)]
pub enum Error {
    Sql(rusqlite::Error),
    Io(std::io::Error),
    Save(fm_core::Error),
    TableRead {
        name: &'static str,
        source: fm_core::Error,
    },
    TableWrite {
        name: &'static str,
        source: rusqlite::Error,
    },
    WrongCatalog(String),
    MissingSnapshot(i64),
    UnknownTable(String),
    /// The table has no key of its own, so a row-level diff has nothing to name a row by.
    NoRowKey(String),
    /// One snapshot's rows carry no hash, because it was imported before rows were hashed.
    NotComparable(String),
    /// Retention was asked to keep no snapshots, which would empty the catalog's history.
    PruneEverything,
    /// `--source` names a save the catalog holds no snapshot of, so a prune would do nothing
    /// while reporting success.
    UnknownSource(String),
    /// Retention deleted the snapshots but could not reclaim the file's pages.
    VacuumFailed {
        snapshots: usize,
        source: rusqlite::Error,
    },
    SourceChanged,
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Sql(error) => write!(out, "SQLite: {error}"),
            Error::Io(error) => error.fmt(out),
            Error::Save(error) => error.fmt(out),
            Error::TableRead { name, source } => write!(out, "{name}: {source}"),
            Error::TableWrite { name, source } => write!(out, "{name}: {source}"),
            Error::WrongCatalog(message) => out.write_str(message),
            Error::MissingSnapshot(id) => write!(out, "no imported save has id {id}"),
            Error::UnknownTable(name) => write!(out, "the catalog has no table named {name:?}"),
            Error::NoRowKey(name) => write!(
                out,
                "the {name} table has no row key; only its row counts are compared"
            ),
            Error::NotComparable(name) => write!(
                out,
                "the {name} rows of one snapshot were imported before rows were hashed; \
                 re-import that save to compare its rows"
            ),
            Error::PruneEverything => {
                out.write_str("keeping no snapshots would empty the catalog; keep at least one")
            }
            Error::UnknownSource(source) => write!(
                out,
                "the catalog holds no snapshot of {source:?}; nothing would be pruned"
            ),
            Error::VacuumFailed { snapshots, source } => write!(
                out,
                "deleted {snapshots} snapshot(s), but the catalog could not be vacuumed ({source}); \
                 the file keeps their pages"
            ),
            Error::SourceChanged => out.write_str("the source save changed during import"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Sql(error) => Some(error),
            Error::Io(error) => Some(error),
            Error::Save(error) => Some(error),
            Error::TableRead { source, .. } => Some(source),
            Error::TableWrite { source, .. } => Some(source),
            Error::VacuumFailed { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<fm_core::Error> for Error {
    fn from(error: fm_core::Error) -> Self {
        Self::Save(error)
    }
}

impl Catalog {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA cache_size=-16000;
             PRAGMA temp_store=MEMORY;",
        )?;
        schema::initialize(&mut connection)?;
        Ok(Self { connection })
    }

    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self> {
        let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute_batch(
            "PRAGMA cache_size=-16000;
             PRAGMA temp_store=MEMORY;",
        )?;
        schema::check(&connection)?;
        Ok(Self { connection })
    }

    pub fn snapshots(&self) -> Result<Vec<Snapshot>> {
        let mut statement = self.connection.prepare(&format!(
            "SELECT {SNAPSHOT_COLUMNS} FROM snapshots ORDER BY id DESC"
        ))?;
        let rows = statement.query_map([], snapshot_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// One committed snapshot by id.
    pub fn snapshot(&self, id: i64) -> Result<Snapshot> {
        self.connection
            .query_row(
                &format!("SELECT {SNAPSHOT_COLUMNS} FROM snapshots WHERE id = ?1"),
                [id],
                snapshot_row,
            )
            .optional()?
            .ok_or(Error::MissingSnapshot(id))
    }

    pub fn table_counts(&self, save_id: i64) -> Result<Vec<(String, i64)>> {
        self.require_snapshot(save_id)?;
        let mut statement = self.connection.prepare(
            "SELECT name, row_count FROM imported_tables WHERE save_id = ?1 ORDER BY name",
        )?;
        let rows = statement.query_map([save_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The club the human manager runs in one snapshot, as `(uid, name)`, or `None` when the
    /// snapshot was imported without `managed-clubs` or records no managed club. A save with
    /// more than one human manager answers with the first the reader emitted.
    pub fn managed_club(&self, save_id: i64) -> Result<Option<(i64, String)>> {
        self.require_snapshot(save_id)?;
        Ok(self
            .connection
            .query_row(
                "SELECT club_uid, club_name FROM managed_clubs
                 WHERE save_id = ?1 AND club_uid IS NOT NULL ORDER BY ordinal LIMIT 1",
                [save_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    ))
                },
            )
            .optional()?)
    }

    /// Page through a native table in its original reader order.
    pub fn table_rows(
        &self,
        save_id: i64,
        name: &str,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<String>> {
        let table = schema::table(name)?;
        self.require_snapshot(save_id)?;
        let dictionary: Vec<u8> = self.connection.query_row(
            "SELECT dictionary FROM imported_tables WHERE save_id = ?1 AND name = ?2",
            params![save_id, name],
            |row| row.get(0),
        )?;
        let mut decoder = zstd::bulk::Decompressor::with_dictionary(&dictionary)?;
        let sql = format!(
            "SELECT payload, payload_bytes FROM {} WHERE save_id = ?1 ORDER BY ordinal LIMIT ?2 OFFSET ?3",
            table.sql,
        );
        let mut statement = self.connection.prepare(&sql)?;
        let mut rows = statement.query(params![save_id, limit, offset])?;
        let mut decoded = Vec::new();
        while let Some(row) = rows.next()? {
            let compressed: &[u8] = row.get_ref(0)?.as_blob().map_err(rusqlite::Error::from)?;
            let size: i64 = row.get(1)?;
            if !(1..=MAX_ROW_BYTES as i64).contains(&size) {
                return Err(Error::WrongCatalog(format!(
                    "{name}: invalid row length ({size} bytes)"
                )));
            }
            let size = size as usize;
            let bytes = decoder.decompress(compressed, size)?;
            if bytes.len() != size {
                return Err(Error::WrongCatalog(format!(
                    "{name}: decoded row length differs from its catalog entry"
                )));
            }
            decoded.push(String::from_utf8(bytes).map_err(|error| {
                Error::WrongCatalog(format!("{name}: decoded row is not UTF-8: {error}"))
            })?);
        }
        Ok(decoded)
    }

    /// Match each typed word as a literal FTS prefix, with case and accents folded.
    pub fn search(&self, save_id: i64, name: &str, limit: u32) -> Result<Vec<SearchResult>> {
        self.require_snapshot(save_id)?;
        let terms = fts_terms(name);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let mut statement = self.connection.prepare(
            "SELECT kind, uid, name FROM search_names
             WHERE search_names MATCH ?1 AND save_id = ?2
             ORDER BY rank, kind, uid, rowid LIMIT ?3",
        )?;
        let rows = statement.query_map(params![terms, save_id, limit], |row| {
            Ok(SearchResult {
                kind: row.get(0)?,
                uid: row.get(1)?,
                name: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The uids of one table whose name matches, with the FTS5 prefix and accent folding the
    /// catalog's name search uses.
    pub fn search_kind(
        &self,
        save_id: i64,
        kind: &str,
        name: &str,
        limit: u32,
    ) -> Result<Vec<i64>> {
        self.require_snapshot(save_id)?;
        let terms = fts_terms(name);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let mut statement = self.connection.prepare(
            "SELECT uid FROM search_names
             WHERE search_names MATCH ?1 AND save_id = ?2 AND kind = ?3
             ORDER BY rank, uid LIMIT ?4",
        )?;
        let rows = statement.query_map(params![terms, save_id, kind, limit], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn require_snapshot(&self, save_id: i64) -> Result<()> {
        self.connection
            .query_row("SELECT id FROM snapshots WHERE id = ?1", [save_id], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?
            .ok_or(Error::MissingSnapshot(save_id))?;
        Ok(())
    }
}

/// An FTS5 query that matches every typed word as a literal prefix.
fn fts_terms(name: &str) -> String {
    name.split_whitespace()
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}
