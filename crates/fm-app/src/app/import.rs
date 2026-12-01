//! The catalog's snapshots and importing the selected save into it, by hand or automatically.

use super::*;

impl FmScoutr {
    /// Read the catalog's committed snapshots off the UI thread. A missing catalog file is not
    /// an error: it only means nothing has been imported yet.
    pub(super) fn start_snapshots_scan(&mut self) {
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            if !path.exists() {
                let _ = sender.send(Worker::Snapshots(Vec::new()));
                return;
            }
            // Opening for write migrates a catalog written by an older build, which is what the
            // browsable views read their columns from. A catalog this process may not write is
            // read as it stands: the views then show the cells it holds and leave the rest
            // empty, rather than failing.
            if let Err(error) = fm_store::Catalog::open(&path) {
                println!("fm-scoutr: catalog left as written: {error}");
            }
            let event = match fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| catalog.snapshots())
            {
                Ok(snapshots) => Worker::Snapshots(snapshots),
                Err(error) => Worker::SnapshotsFailed(error.to_string()),
            };
            let _ = sender.send(event);
        });
    }

    pub(super) fn import_running(&self) -> bool {
        self.import
            .as_ref()
            .is_some_and(|import| import.error.is_none())
    }

    /// Import a save the game has written since its snapshot, when the reader opted in.
    ///
    /// The watcher already knows only that a folder changed. This compares the selected save's
    /// file time with the snapshot imported from it, and records the revision it tried so a
    /// failed import does not loop until the file is written again.
    pub(super) fn maybe_auto_import(&mut self, cx: &mut Context<Self>) {
        if !self.display_preferences.auto_import
            || self.import.is_some()
            || self.remove_running.is_some()
        {
            return;
        }
        let Some(entry) = self.selected_entry() else {
            return;
        };
        if entry.info.is_none() {
            return;
        }
        let Some(snapshot) = self.selected_snapshot() else {
            return;
        };
        if saves_list::written_since_import(entry, snapshot).is_none() {
            return;
        }
        let key = (entry.path.clone(), entry.modified);
        if self.auto_import_attempt.as_ref() == Some(&key) {
            return;
        }
        self.auto_import_attempt = Some(key.clone());
        println!(
            "fm-scoutr: auto-importing {} after the game wrote it",
            key.0.display()
        );
        self.start_import(cx);
    }

    pub(super) fn start_import(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        if self.import_running() {
            return;
        }
        if let Some(parent) = self.catalog_path.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            self.catalog_error = Some(format!("{}: {error}", parent.display()));
            cx.notify();
            return;
        }
        let save = entry.path.clone();
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        self.import = Some(ImportState {
            save: save.clone(),
            completed: 0,
            total: fm_core::tables::IMPLEMENTED.len(),
            table: String::from("opening the save"),
            rows: 0,
            lines: Vec::new(),
            error: None,
        });
        println!("fm-scoutr: importing {}", save.display());
        thread::spawn(move || {
            // The map is looked for here rather than when the window opened, so a file dropped
            // in place is read by the next import without a restart. A map that is there but
            // does not read stops the import instead of leaving every competition unnamed.
            let names = match crate::names::load() {
                Ok(names) => names,
                Err(error) => {
                    let _ = sender.send(Worker::ImportFailed(error.to_string()));
                    return;
                }
            };
            let result = fm_store::Catalog::open(&path).and_then(|mut catalog| {
                let id = catalog.ingest_with_names(&save, names.as_ref(), |progress| {
                    let _ = sender.send(Worker::Import(progress));
                })?;
                catalog
                    .snapshots()?
                    .into_iter()
                    .find(|snapshot| snapshot.id == id)
                    .ok_or_else(|| {
                        fm_store::Error::WrongCatalog(format!(
                            "snapshot {id} disappeared after its import committed"
                        ))
                    })
            });
            let event = match result {
                Ok(snapshot) => Worker::Imported(snapshot),
                Err(error) => Worker::ImportFailed(error.to_string()),
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }
}
