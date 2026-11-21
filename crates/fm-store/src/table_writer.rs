//! Insert table batches with a stable per-snapshot dictionary.

use fm_core::{ColumnValue, RowBatch};
use rusqlite::types::{ToSqlOutput, Value, ValueRef};
use rusqlite::{Statement, ToSql, Transaction, params};
use sha2::{Digest, Sha256};

use crate::schema;

pub(super) struct TableWriter<'tx> {
    /// The insert for rows whose columns only exist in their JSON.
    insert_json: Statement<'tx>,
    /// The insert for rows whose reader projected the columns.
    insert_columns: Statement<'tx>,
    save_id: i64,
    row_count: usize,
    dictionary: Vec<u8>,
    pending: Vec<PendingRow>,
    compressor: Option<zstd::bulk::Compressor<'static>>,
    payload: Vec<u8>,
}

/// A row held back until the table's dictionary is complete.
struct PendingRow {
    json: String,
    columns: Vec<Value>,
}

impl<'tx> TableWriter<'tx> {
    pub(super) fn new(
        tx: &'tx Transaction<'_>,
        table: &schema::Table,
        save_id: i64,
    ) -> rusqlite::Result<Self> {
        Ok(Self {
            insert_json: tx.prepare(&table.insert_sql())?,
            insert_columns: tx.prepare(&table.insert_columns_sql())?,
            save_id,
            row_count: 0,
            dictionary: Vec::with_capacity(crate::DICTIONARY_BYTES),
            pending: Vec::new(),
            compressor: None,
            payload: Vec::new(),
        })
    }

    pub(super) fn write(&mut self, batch: RowBatch<'_>) -> rusqlite::Result<()> {
        let width = batch.width;
        for (index, json) in batch.json.iter().enumerate() {
            let columns = &batch.columns[index * width..(index + 1) * width];
            if self.compressor.is_some() {
                self.insert_row(json, columns)?;
                continue;
            }
            // Use the same dictionary whether the rows arrive at once or across batches.
            let needed = crate::DICTIONARY_BYTES - self.dictionary.len();
            self.dictionary.extend(json.bytes().take(needed));
            self.pending.push(PendingRow {
                json: json.clone(),
                columns: columns.iter().map(owned).collect(),
            });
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
            self.compress(&row.json)?;
            if row.columns.is_empty() {
                self.execute_json(&row.json)?;
            } else {
                self.execute_columns(&row.json, row.columns)?;
            }
            self.row_count += 1;
        }
        Ok(())
    }

    fn insert_row(&mut self, json: &str, columns: &[ColumnValue<'_>]) -> rusqlite::Result<()> {
        self.compress(json)?;
        if columns.is_empty() {
            self.execute_json(json)?;
        } else {
            self.execute_columns(json, columns.iter().copied().map(Bound))?;
        }
        self.row_count += 1;
        Ok(())
    }

    fn compress(&mut self, json: &str) -> rusqlite::Result<()> {
        self.payload.clear();
        let capacity = zstd::zstd_safe::compress_bound(json.len());
        self.payload.reserve(capacity);
        self.compressor
            .as_mut()
            .expect("the dictionary is ready")
            .compress_to_buffer(json.as_bytes(), &mut self.payload)
            .map_err(compression_error)?;
        Ok(())
    }

    fn execute_json(&mut self, json: &str) -> rusqlite::Result<()> {
        self.insert_json.execute(params![
            self.save_id,
            self.row_count as i64,
            self.payload,
            json.len() as i64,
            row_hash(json),
            json,
        ])?;
        Ok(())
    }

    /// Insert the compressed row, binding each projected column instead of letting SQLite
    /// parse it back out of the JSON.
    fn execute_columns(
        &mut self,
        json: &str,
        columns: impl IntoIterator<Item = impl ToSql>,
    ) -> rusqlite::Result<()> {
        let statement = &mut self.insert_columns;
        statement.raw_bind_parameter(1, self.save_id)?;
        statement.raw_bind_parameter(2, self.row_count as i64)?;
        statement.raw_bind_parameter(3, &self.payload[..])?;
        statement.raw_bind_parameter(4, json.len() as i64)?;
        statement.raw_bind_parameter(5, row_hash(json))?;
        for (index, column) in columns.into_iter().enumerate() {
            statement.raw_bind_parameter(index + 6, column)?;
        }
        statement.raw_execute()?;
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

/// A projected column as a SQLite parameter.
struct Bound<'a>(ColumnValue<'a>);

impl ToSql for Bound<'_> {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(match &self.0 {
            ColumnValue::Null => ToSqlOutput::Borrowed(ValueRef::Null),
            ColumnValue::Integer(value) => ToSqlOutput::Borrowed(ValueRef::Integer(*value)),
            ColumnValue::Text(text) => ToSqlOutput::Borrowed(ValueRef::Text(text.as_bytes())),
        })
    }
}

fn owned(column: &ColumnValue<'_>) -> Value {
    match column {
        ColumnValue::Null => Value::Null,
        ColumnValue::Integer(value) => Value::Integer(*value),
        ColumnValue::Text(text) => Value::Text(text.to_string()),
    }
}

fn compression_error(error: std::io::Error) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(error))
}

/// A row's identity for comparing two snapshots: the first eight bytes of the SHA-256 of its
/// JSON, the same hash the container digests use.
///
/// The compressed payload cannot serve this purpose: each snapshot trains its own Zstandard
/// dictionary from its own rows, so a byte-identical row compresses differently in two
/// snapshots. The JSON is what a row means, so the JSON is what gets hashed, as it is written.
fn row_hash(json: &str) -> i64 {
    let digest = Sha256::digest(json.as_bytes());
    i64::from_be_bytes(digest[..8].try_into().expect("the first eight bytes"))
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
