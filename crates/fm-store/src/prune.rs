//! Retention for the catalog: keeping a snapshot costs about 400 MB, so a series of imports of
//! one save is only useful up to a point.
//!
//! A save's snapshots are the rows whose `source` is the same file, and the newest is the one a
//! reader usually wants; an older one is worth keeping for a comparison and not worth keeping
//! indefinitely. Pruning keeps the newest `keep` per source and deletes the rest, then vacuums
//! the file, because deleting rows from SQLite frees pages inside the file rather than space on
//! the disk.
//!
//! Deletion is explicit, never a side effect of an import: an import that silently dropped the
//! snapshot a comparison was about to read would be the worse surprise. `fm catalog-prune` is
//! the only caller.

use std::collections::HashMap;

use rusqlite::TransactionBehavior;

use crate::{Catalog, Error, Result, Snapshot};

impl Catalog {
    /// Delete every snapshot beyond the newest `keep` of each save, and reclaim the space.
    ///
    /// Returns the snapshots it deleted, newest first, so a caller can say what went.
    pub fn prune(&mut self, keep: u32) -> Result<Vec<Snapshot>> {
        self.prune_matching(keep, None)
    }

    /// The same, for one save only: `source` is the path the snapshot records.
    pub fn prune_source(&mut self, source: &str, keep: u32) -> Result<Vec<Snapshot>> {
        self.prune_matching(keep, Some(source))
    }

    /// The snapshots pruning would delete, newest first, without deleting anything.
    ///
    /// `source` limits it to one save's series; without it every save is counted on its own.
    pub fn prunable(&self, keep: u32, source: Option<&str>) -> Result<Vec<Snapshot>> {
        if keep == 0 {
            return Err(Error::PruneEverything);
        }
        // An import records the canonical path it read, so `--source ./saves/x.fm` has to be
        // resolved the same way or it matches nothing and reports success.
        let wanted = source.map(normalise);
        // `snapshots()` is newest first, so the first `keep` of a source are the ones to keep.
        let mut seen: HashMap<String, u32> = HashMap::new();
        let mut doomed = Vec::new();
        let mut matched = false;
        for snapshot in self.snapshots()? {
            if let Some(wanted) = &wanted {
                if *wanted != snapshot.source {
                    continue;
                }
                matched = true;
            }
            let taken = seen.entry(snapshot.source.clone()).or_default();
            *taken += 1;
            if *taken > keep {
                doomed.push(snapshot);
            }
        }
        if wanted.is_some() && !matched {
            return Err(Error::UnknownSource(source.unwrap_or_default().to_owned()));
        }
        Ok(doomed)
    }

    fn prune_matching(&mut self, keep: u32, source: Option<&str>) -> Result<Vec<Snapshot>> {
        let doomed = self.prunable(keep, source)?;
        if doomed.is_empty() {
            return Ok(doomed);
        }
        // The cascade is what removes a snapshot's rows; a connection opened read-only for
        // another purpose would delete the snapshot and orphan hundreds of megabytes of rows.
        // The pragma is a no-op inside a transaction, so it is set before one starts.
        self.connection.pragma_update(None, "foreign_keys", true)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for snapshot in &doomed {
            // The name search is a virtual table, so it has no foreign key to cascade from the
            // snapshot; its rows are deleted here or they would answer for a save that is gone.
            transaction.execute("DELETE FROM search_names WHERE save_id = ?1", [snapshot.id])?;
            transaction.execute("DELETE FROM snapshots WHERE id = ?1", [snapshot.id])?;
        }
        transaction.commit()?;
        // Every table row and `imported_tables` entry went with the snapshot through the foreign
        // keys; without this the file keeps their pages and the disk keeps the cost. A vacuum
        // that fails must not read as "nothing was deleted" — the deletions are committed.
        self.connection
            .execute_batch("VACUUM")
            .map_err(|source| Error::VacuumFailed {
                snapshots: doomed.len(),
                source,
            })?;
        Ok(doomed)
    }
}

/// The path a save is known by: the same canonical form an import records, and the given spelling
/// when the file is not there to resolve.
fn normalise(source: &str) -> String {
    std::path::Path::new(source)
        .canonicalize()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| source.to_owned())
}
