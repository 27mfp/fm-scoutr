//! Insert table batches with a stable per-snapshot dictionary.

use rusqlite::{Statement, Transaction, params};

use crate::schema;

pub(super) struct TableWriter<'tx> {
    insert: Statement<'tx>,
    save_id: i64,
    row_count: usize,
    dictionary: Vec<u8>,
    pending: Vec<String>,
    compressor: Option<zstd::bulk::Compressor<'static>>,
    payload: Vec<u8>,
}

impl<'tx> TableWriter<'tx> {
    pub(super) fn new(
        tx: &'tx Transaction<'_>,
        table: &schema::Table,
        save_id: i64,
    ) -> rusqlite::Result<Self> {
        Ok(Self {
            insert: tx.prepare(&table.insert_sql())?,
            save_id,
            row_count: 0,
            dictionary: Vec::with_capacity(crate::DICTIONARY_BYTES),
            pending: Vec::new(),
            compressor: None,
            payload: Vec::new(),
        })
    }

    pub(super) fn write(&mut self, rows: &[String]) -> rusqlite::Result<()> {
        for row in rows {
            if self.compressor.is_some() {
                self.insert_row(row)?;
                continue;
            }
            // Use the same dictionary whether the rows arrive at once or across batches.
            let needed = crate::DICTIONARY_BYTES - self.dictionary.len();
            self.dictionary.extend(row.bytes().take(needed));
            self.pending.push(row.clone());
            if self.dictionary.len() == crate::DICTIONARY_BYTES {
                self.start_compressor()?;
            }
        }
        Ok(())
    }

    fn start_compressor(&mut self) -> rusqlite::Result<()> {
        self.compressor = Some(
            zstd::bulk::Compressor::with_dictionary(1, &self.dictionary)
                .map_err(compression_error)?,
        );
        for row in std::mem::take(&mut self.pending) {
            self.insert_row(&row)?;
        }
        Ok(())
    }

    fn insert_row(&mut self, row: &str) -> rusqlite::Result<()> {
        self.payload.clear();
        let capacity = zstd::zstd_safe::compress_bound(row.len());
        self.payload.reserve(capacity);
        self.compressor
            .as_mut()
            .expect("the dictionary is ready")
            .compress_to_buffer(row.as_bytes(), &mut self.payload)
            .map_err(compression_error)?;
        self.insert.execute(params![
            self.save_id,
            self.row_count as i64,
            self.payload,
            row.len() as i64,
            row,
        ])?;
        self.row_count += 1;
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        tx: &Transaction<'_>,
        table: &schema::Table,
    ) -> rusqlite::Result<usize> {
        if self.compressor.is_none() {
            self.start_compressor()?;
        }
        index_names(tx, table, self.save_id)?;
        tx.execute(
            "INSERT INTO imported_tables(save_id, name, row_count, dictionary) VALUES (?1, ?2, ?3, ?4)",
            params![self.save_id, table.name, self.row_count as i64, self.dictionary],
        )?;
        Ok(self.row_count)
    }
}

fn compression_error(error: std::io::Error) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(error))
}

fn index_names(tx: &Transaction<'_>, table: &schema::Table, save_id: i64) -> rusqlite::Result<()> {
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
    Ok(())
}
