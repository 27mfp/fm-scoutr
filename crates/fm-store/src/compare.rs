//! Comparing two committed snapshots of one catalog.
//!
//! A snapshot stores each row's projected columns and its JSON, and nothing about the save it
//! came from that two imports share. So a row is compared by what it means — the columns that
//! name it and the hash of its JSON — rather than by its position, which changes when any row
//! is added or removed before it.
//!
//! Rows are grouped by their key and their hash, and the two snapshots' groups are compared as
//! multisets. That handles the two cases a simpler join would get wrong: a key that is not
//! unique (two contracts for one player at one club) and identical rows under one key, which
//! must count twice or not at all. A table with no key of its own is compared the same way
//! without the key, which still says how many rows appeared, changed and went, but not which.
//!
//! Neither side is decompressed: a snapshot imported before rows were hashed has an empty hash
//! column, and is reported as not comparable rather than read back row by row to pretend
//! otherwise.

use rusqlite::params;
use rusqlite::types::ValueRef;

use crate::schema::{self, Table};
use crate::{Catalog, Error, Result, Snapshot};

/// How one row, or one key's worth of rows, differs between two snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// The key is only in the newer snapshot.
    Added,
    /// The key is only in the older snapshot.
    Removed,
    /// The key is in both, and its rows are not the same.
    Changed,
}

/// What one table differs by between two snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableDiff {
    pub table: &'static str,
    /// The columns that name a row's identity; empty when rows are compared by content alone.
    pub key: &'static [&'static str],
    /// False when the snapshot never imported this table, which is not the same as importing
    /// it and finding no rows: an older build's catalog lacks the tables added since.
    pub old_imported: bool,
    pub new_imported: bool,
    /// False when either snapshot's rows carry no hash, so only row counts can be compared.
    pub comparable: bool,
    pub old_rows: i64,
    pub new_rows: i64,
    /// Rows that are in both snapshots under an unchanged key and hash.
    pub unchanged: i64,
    pub added: i64,
    pub removed: i64,
    /// Keys only in the newer snapshot, only in the older one, and in both with changed rows.
    pub keys_added: i64,
    pub keys_removed: i64,
    pub keys_changed: i64,
}

impl TableDiff {
    /// Whether the table changed at all, in rows or in keys.
    pub fn is_empty(&self) -> bool {
        self.added == 0 && self.removed == 0
    }
}

/// Two snapshots and what every table differs by between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotDiff {
    pub old: Snapshot,
    pub new: Snapshot,
    pub tables: Vec<TableDiff>,
}

/// One key that differs, with the name the snapshot holds for it where the table indexes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowDiff {
    /// The key columns' values, rendered in [`TableDiff::key`] order.
    pub key: Vec<String>,
    pub name: Option<String>,
    pub change: Change,
}

impl Catalog {
    /// Every table's difference between two committed snapshots, in the registry's order.
    pub fn compare(&self, old: i64, new: i64) -> Result<SnapshotDiff> {
        let old_snapshot = self.snapshot(old)?;
        let new_snapshot = self.snapshot(new)?;
        let mut tables = Vec::with_capacity(schema::TABLES.len());
        for table in schema::TABLES {
            tables.push(self.compare_table(table, old, new)?);
        }
        Ok(SnapshotDiff {
            old: old_snapshot,
            new: new_snapshot,
            tables,
        })
    }

    /// One table's difference, which is the whole of `compare` for a single table.
    fn compare_table(&self, table: &Table, old: i64, new: i64) -> Result<TableDiff> {
        let old_rows = self.imported_rows(table, old)?;
        let new_rows = self.imported_rows(table, new)?;
        let comparable = self.has_row_hashes(table, old)? && self.has_row_hashes(table, new)?;
        let mut diff = TableDiff {
            table: table.name,
            key: table.key(),
            old_imported: old_rows.is_some(),
            new_imported: new_rows.is_some(),
            comparable,
            old_rows: old_rows.unwrap_or(0),
            new_rows: new_rows.unwrap_or(0),
            unchanged: 0,
            added: 0,
            removed: 0,
            keys_added: 0,
            keys_removed: 0,
            keys_changed: 0,
        };
        if !comparable {
            return Ok(diff);
        }
        // The groups are the comparison's unit: one per key and row content, with how many
        // identical rows it stands for. `EXCEPT` then answers what only one side has, and a
        // group that appears in neither answer is unchanged.
        let sql = format!(
            "WITH old_groups AS MATERIALIZED ({old_groups}),
                  new_groups AS MATERIALIZED ({new_groups}),
                  removed_groups AS MATERIALIZED (
                      SELECT * FROM old_groups EXCEPT SELECT * FROM new_groups),
                  added_groups AS MATERIALIZED (
                      SELECT * FROM new_groups EXCEPT SELECT * FROM old_groups)
             SELECT coalesce((SELECT sum(n) FROM old_groups), 0),
                    coalesce((SELECT sum(n) FROM removed_groups), 0),
                    coalesce((SELECT sum(n) FROM added_groups), 0){key_counts}",
            old_groups = groups_sql(table, 1),
            new_groups = groups_sql(table, 2),
            key_counts = key_counts_sql(table),
        );
        self.connection.query_row(&sql, [old, new], |row| {
            let unchanged = row.get::<_, i64>(0)?;
            diff.removed = row.get(1)?;
            diff.added = row.get(2)?;
            diff.unchanged = unchanged - diff.removed;
            if !diff.key.is_empty() {
                diff.keys_added = row.get(3)?;
                diff.keys_removed = row.get(4)?;
                diff.keys_changed = row.get(5)?;
            }
            Ok(())
        })?;
        Ok(diff)
    }

    /// The keys that differ in one table, changed keys first, then added, then removed.
    ///
    /// A table with no key of its own has nothing to name a row by, so asking for its rows is
    /// an error rather than a list of hashes.
    pub fn compare_rows(&self, old: i64, new: i64, name: &str, limit: u32) -> Result<Vec<RowDiff>> {
        let table = schema::table(name)?;
        let keys = table.key();
        if keys.is_empty() {
            return Err(Error::NoRowKey(name.to_owned()));
        }
        self.snapshot(old)?;
        self.snapshot(new)?;
        if !self.has_row_hashes(table, old)? || !self.has_row_hashes(table, new)? {
            return Err(Error::NotComparable(name.to_owned()));
        }
        let key_list = keys.join(", ");
        let sql = format!(
            "WITH old_groups AS MATERIALIZED ({old_groups}),
                  new_groups AS MATERIALIZED ({new_groups}),
                  removed_groups AS MATERIALIZED (
                      SELECT * FROM old_groups EXCEPT SELECT * FROM new_groups),
                  added_groups AS MATERIALIZED (
                      SELECT * FROM new_groups EXCEPT SELECT * FROM old_groups),
                  changed_keys AS (
                      SELECT {key_list} FROM removed_groups
                      INTERSECT SELECT {key_list} FROM new_groups
                      UNION
                      SELECT {key_list} FROM added_groups
                      INTERSECT SELECT {key_list} FROM old_groups),
                  added_keys AS (
                      SELECT {key_list} FROM added_groups
                      EXCEPT SELECT {key_list} FROM old_groups),
                  removed_keys AS (
                      SELECT {key_list} FROM removed_groups
                      EXCEPT SELECT {key_list} FROM new_groups)
             SELECT 1 AS kind, c.{key_list}, {new_name} FROM changed_keys AS c
             UNION ALL
             SELECT 2, a.{key_list}, {added_name} FROM added_keys AS a
             UNION ALL
             SELECT 3, r.{key_list}, {old_name} FROM removed_keys AS r
             ORDER BY 1, {order}
             LIMIT ?3",
            old_groups = groups_sql(table, 1),
            new_groups = groups_sql(table, 2),
            new_name = name_sql(table, "c", 2),
            added_name = name_sql(table, "a", 2),
            old_name = name_sql(table, "r", 1),
            order = (2..=keys.len() + 1)
                .map(|position| position.to_string())
                .collect::<Vec<_>>()
                .join(", "),
        );
        let mut statement = self.connection.prepare(&sql)?;
        let mut rows = statement.query(params![old, new, i64::from(limit)])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let change = match row.get::<_, i64>(0)? {
                1 => Change::Changed,
                2 => Change::Added,
                _ => Change::Removed,
            };
            let key = (0..keys.len())
                .map(|index| row.get_ref(index + 1).map(cell))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let name = match row.get_ref(keys.len() + 1)? {
                ValueRef::Text(text) => Some(String::from_utf8_lossy(text).into_owned()),
                _ => None,
            };
            out.push(RowDiff { key, name, change });
        }
        Ok(out)
    }

    /// How many rows the snapshot imported for one table, or `None` when it imported none.
    fn imported_rows(&self, table: &Table, save_id: i64) -> Result<Option<i64>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .connection
            .query_row(
                "SELECT row_count FROM imported_tables WHERE save_id = ?1 AND name = ?2",
                params![save_id, table.name],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Whether a snapshot's rows for one table carry a hash.
    ///
    /// One row answers it: an import writes a table in one transaction, so its rows are all
    /// hashed or none are, and an empty table has nothing to compare either way.
    fn has_row_hashes(&self, table: &Table, save_id: i64) -> Result<bool> {
        use rusqlite::OptionalExtension;
        let hash: Option<Option<i64>> = self
            .connection
            .query_row(
                &format!(
                    "SELECT row_hash FROM {} WHERE save_id = ?1 LIMIT 1",
                    table.sql
                ),
                [save_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(!matches!(hash, Some(None)))
    }
}

/// One snapshot's rows as comparison groups: the key, the row's hash and how many rows share
/// both. `side` is the statement parameter the snapshot id arrives in.
fn groups_sql(table: &Table, side: u8) -> String {
    let keys = table.key();
    let group_by = match keys.is_empty() {
        true => "row_hash".to_owned(),
        false => format!("{}, row_hash", keys.join(", ")),
    };
    format!(
        "SELECT {group_by}, count(*) AS n FROM {} WHERE save_id = ?{side} GROUP BY {group_by}",
        table.sql,
    )
}

/// The key counts of the summary query: keys only in the new snapshot, only in the old one,
/// and in both with rows that differ. A table without a key has none of them.
fn key_counts_sql(table: &Table) -> String {
    let keys = table.key();
    if keys.is_empty() {
        return String::new();
    }
    let key_list = keys.join(", ");
    format!(
        ",
                    (SELECT count(*) FROM (
                        SELECT {key_list} FROM new_groups EXCEPT SELECT {key_list} FROM old_groups)),
                    (SELECT count(*) FROM (
                        SELECT {key_list} FROM old_groups EXCEPT SELECT {key_list} FROM new_groups)),
                    (SELECT count(*) FROM (
                        SELECT {key_list} FROM removed_groups
                        INTERSECT SELECT {key_list} FROM new_groups
                        UNION
                        SELECT {key_list} FROM added_groups
                        INTERSECT SELECT {key_list} FROM old_groups))"
    )
}

/// The row's name in the snapshot its key subquery came from, or `NULL` where the table names
/// its rows by something other than the column its name search indexes.
///
/// Only the four tables the window searches by name hold a name keyed by the row's uid, and
/// those keys are unique, so the subquery answers once.
fn name_sql(table: &Table, alias: &str, side: u8) -> String {
    let keys = table.key();
    let named = table
        .search
        .filter(|(key, _)| keys.len() == 1 && keys[0] == *key);
    let Some((_, name)) = named else {
        return "NULL".to_owned();
    };
    let matched = keys
        .iter()
        .map(|key| format!("r.{key} = {alias}.{key}"))
        .collect::<Vec<_>>()
        .join(" AND ");
    format!(
        "(SELECT r.{name} FROM {table} r WHERE r.save_id = ?{side} AND {matched} LIMIT 1)",
        table = table.sql,
    )
}

/// A key value as text, so a key of mixed types renders the same way everywhere.
fn cell(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => String::from("-"),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => number.to_string(),
        ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
        ValueRef::Blob(_) => String::from("<blob>"),
    }
}
