use std::fs;
use std::path::Path;
use std::time::{Instant, SystemTime};

use fm_core::{Container, SaveInfo, tables};
use rusqlite::{Transaction, TransactionBehavior, params};

use crate::{Catalog, Error, Result, schema};

pub struct Progress {
    pub table: &'static str,
    pub completed: usize,
    pub total: usize,
    pub rows: usize,
    pub seconds: f64,
}

impl Catalog {
    /// Append one snapshot in a single transaction, including all table rows and their search
    /// entries. Readers of the catalog continue seeing the previous committed snapshots.
    pub fn ingest(
        &mut self,
        source: impl AsRef<Path>,
        mut progress: impl FnMut(Progress),
    ) -> Result<i64> {
        let source = source.as_ref().canonicalize()?;
        let stamp = SourceStamp::read(&source)?;
        let container = Container::open(&source)?;
        let info = SaveInfo::read(&container)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let save_id = insert_snapshot(&transaction, &source, &container, &info)?;
        let total = tables::IMPLEMENTED.len();
        for (index, &name) in tables::IMPLEMENTED.iter().enumerate() {
            let started = Instant::now();
            let table = schema::table(name)?;
            let read = tables::read(&container, &info, name)
                .map_err(|source| Error::TableRead { name, source })?
                .ok_or_else(|| Error::UnknownTable(name.into()))?;
            insert_table(&transaction, table, save_id, &read.rows)
                .map_err(|source| Error::TableWrite { name, source })?;
            progress(Progress {
                table: name,
                completed: index + 1,
                total,
                rows: read.rows.len(),
                seconds: started.elapsed().as_secs_f64(),
            });
        }
        if stamp != SourceStamp::read(&source)? || container.file_size() != stamp.size {
            return Err(Error::SourceChanged);
        }
        transaction.commit()?;
        Ok(save_id)
    }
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

pub(super) fn insert_table(
    tx: &Transaction<'_>,
    table: &schema::Table,
    save_id: i64,
    rows: &[String],
) -> rusqlite::Result<()> {
    // The first few rows contain the field names and common values that repeat in this table.
    let dictionary: Vec<u8> = rows
        .iter()
        .flat_map(|row| row.bytes())
        .take(crate::DICTIONARY_BYTES)
        .collect();
    let compression_error = |error| rusqlite::Error::ToSqlConversionFailure(Box::new(error));
    let mut compressor =
        zstd::bulk::Compressor::with_dictionary(1, &dictionary).map_err(compression_error)?;
    let mut insert = tx.prepare(&table.insert_sql())?;
    for (ordinal, row) in rows.iter().enumerate() {
        let payload = compressor
            .compress(row.as_bytes())
            .map_err(compression_error)?;
        insert.execute(params![
            save_id,
            ordinal as i64,
            payload,
            row.len() as i64,
            row
        ])?;
    }
    if let Some((uid, name)) = table.search {
        tx.execute(
            &format!(
                "INSERT INTO search_names (name, save_id, kind, uid)
                 SELECT {name}, save_id, ?1, {uid} FROM {}
                 WHERE save_id = ?2 AND {uid} IS NOT NULL AND {name} IS NOT NULL AND {name} <> ''",
                table.sql,
            ),
            params![table.name, save_id],
        )?;
    }
    tx.execute(
        "INSERT INTO imported_tables(save_id, name, row_count, dictionary) VALUES (?1, ?2, ?3, ?4)",
        params![save_id, table.name, rows.len() as i64, dictionary],
    )?;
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
