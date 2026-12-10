//! Imports a save's tables into the catalog as one snapshot, reporting progress.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use fm_core::names::CompetitionNames;
use fm_core::{Container, ReadSession, SaveFile, SaveInfo, tables};
use rusqlite::{Transaction, TransactionBehavior, params};

use crate::table_writer::TableWriter;
use crate::{Catalog, Error, Result, schema};

pub struct Progress {
    pub table: &'static str,
    pub completed: usize,
    pub total: usize,
    pub rows: usize,
    pub seconds: f64,
    pub read_seconds: f64,
    pub write_seconds: f64,
}

impl Catalog {
    /// Append one snapshot in a single transaction, including all table rows and their search
    /// entries. Readers of the catalog continue seeing the previous committed snapshots.
    pub fn ingest(
        &mut self,
        source: impl AsRef<Path>,
        progress: impl FnMut(Progress),
    ) -> Result<i64> {
        self.ingest_with_names(source, None, progress)
    }

    /// Append one snapshot, naming competitions from `names` when a map is supplied.
    pub fn ingest_with_names(
        &mut self,
        source: impl AsRef<Path>,
        names: Option<&CompetitionNames>,
        mut progress: impl FnMut(Progress),
    ) -> Result<i64> {
        let source = source.as_ref().canonicalize()?;
        let stamp = SourceStamp::read(&source)?;
        let save = SaveFile::open(&source)?;
        let container = save.container();
        let info = save.info();
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let save_id = insert_snapshot(&transaction, &source, &container, &info)?;
        let reader = match names {
            Some(names) => save.session_with_names(names),
            None => save.session(),
        };
        let total = tables::IMPLEMENTED.len();
        for (index, &name) in tables::IMPLEMENTED.iter().enumerate() {
            let started = Instant::now();
            let table = schema::table(name)?;
            let (rows, write_time) = ingest_table(&transaction, table, save_id, &reader)?;
            let elapsed = started.elapsed();
            progress(Progress {
                table: name,
                completed: index + 1,
                total,
                rows,
                seconds: elapsed.as_secs_f64(),
                read_seconds: elapsed.saturating_sub(write_time).as_secs_f64(),
                write_seconds: write_time.as_secs_f64(),
            });
        }
        if stamp != SourceStamp::read(&source)? || container.file_size() != stamp.size {
            return Err(Error::SourceChanged);
        }
        transaction.commit()?;
        Ok(save_id)
    }
}

fn ingest_table(
    tx: &Transaction<'_>,
    table: &schema::Table,
    save_id: i64,
    reader: &ReadSession<'_>,
) -> Result<(usize, Duration)> {
    let name = table.name;
    let write_error = |source| Error::TableWrite { name, source };
    let width = table.width();
    let started = Instant::now();
    let mut writer = TableWriter::new(tx, table, save_id).map_err(write_error)?;
    let mut write_time = started.elapsed();
    let found = reader
        .read_import_batches(name, |batch| {
            let projected = batch.columns.len();
            if batch.width != 0 && (batch.width != width || projected != batch.json.len() * width) {
                return Err(Error::WrongCatalog(format!(
                    "{name}: a batch of {} rows projects {projected} columns, not {width} per row",
                    batch.json.len()
                )));
            }
            let started = Instant::now();
            writer.write(batch).map_err(write_error)?;
            write_time += started.elapsed();
            Ok(())
        })
        .map_err(|error| match error {
            Error::Save(source) => Error::TableRead { name, source },
            other => other,
        })?;
    if !found {
        return Err(Error::UnknownTable(name.into()));
    }
    let started = Instant::now();
    let rows = writer.finish(tx, table).map_err(write_error)?;
    Ok((rows, write_time + started.elapsed()))
}

fn insert_snapshot(
    tx: &Transaction<'_>,
    source: &Path,
    container: &Container,
    info: &SaveInfo,
) -> Result<i64> {
    let size = i64::try_from(container.file_size())
        .map_err(|_| Error::WrongCatalog("save is too large for a SQLite size field".into()))?;
    tx.execute(
        "INSERT INTO snapshots(source, save_name, game, build, game_date, size_bytes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            source.to_string_lossy(),
            &container.save_name,
            &info.game,
            &info.build,
            info.game_date.map(|date| date.to_string()),
            size,
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

#[cfg(test)]
pub(super) fn insert_table(
    tx: &Transaction<'_>,
    table: &schema::Table,
    save_id: i64,
    rows: &[String],
) -> rusqlite::Result<()> {
    let mut writer = TableWriter::new(tx, table, save_id)?;
    writer.write(fm_core::RowBatch {
        json: rows,
        width: 0,
        columns: &[],
    })?;
    writer.finish(tx, table)?;
    Ok(())
}

#[derive(PartialEq, Eq)]
struct SourceStamp {
    size: u64,
    modified: SystemTime,
    #[cfg(unix)]
    file_identity: (u64, u64),
}

impl SourceStamp {
    fn read(path: &Path) -> std::io::Result<Self> {
        let metadata = fs::metadata(path)?;
        Ok(Self {
            size: metadata.len(),
            modified: metadata.modified()?,
            #[cfg(unix)]
            file_identity: {
                use std::os::unix::fs::MetadataExt;
                (metadata.dev(), metadata.ino())
            },
        })
    }
}
