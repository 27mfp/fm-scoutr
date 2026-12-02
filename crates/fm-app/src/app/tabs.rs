//! Switching tabs, and the reads behind Compare, Saves, Tables and Squad, each on a worker.

use super::*;

impl FmScoutr {
    /// Switch the table under the identity. A catalog view reads its rows on first sight, and
    /// keeps them when the reader switches back and forth.
    pub(super) fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        if self.show_settings {
            self.show_settings = false;
        }
        if self.view == view {
            cx.notify();
            return;
        }
        self.view = view;
        self.name_search = None;
        self.search_error = None;
        self.export = None;
        self.load_catalog_rows();
        self.start_compare(cx);
        self.start_squad(cx);
        self.start_saves(cx);
        self.start_tables(cx);
        self.refilter(cx);
        cx.notify();
    }

    /// Read the pair the Compare tab shows off the UI thread, once per pair. Only that tab
    /// reads comparisons, so a caller never has to look at the view first.
    pub(super) fn start_compare(&mut self, cx: &mut Context<Self>) {
        if self.view != View::Compare {
            return;
        }
        let Some((old, new)) = self.compare.pending(&self.snapshots) else {
            cx.notify();
            return;
        };
        self.compare.reading(old, new);
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let event = match fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| catalog.compare(old, new))
            {
                Ok(diff) => Worker::Compared {
                    old,
                    new,
                    read: CompareRead::Tables(Box::new(diff)),
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::CompareFailed {
                    old,
                    new,
                    table: None,
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }

    /// Pick one summary row and read its differing keys off the UI thread. The pair comes from
    /// the pane, so a click that arrives while another read is in flight still asks for the
    /// pair on screen rather than for the pickers' next move.
    pub(super) fn start_compare_keys(&mut self, table: &'static str, cx: &mut Context<Self>) {
        let Some((old, new, columns)) = self.compare.select_table(table) else {
            cx.notify();
            return;
        };
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let event = match fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| catalog.compare_rows(old, new, table, compare_view::KEY_LIMIT))
            {
                Ok(rows) => Worker::Compared {
                    old,
                    new,
                    // Formatting the lines here keeps a value of tens of thousands of
                    // characters off the UI thread; the pane only ever renders their previews.
                    read: CompareRead::Keys {
                        table,
                        lines: compare_view::key_lines(&rows, columns),
                    },
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::CompareFailed {
                    old,
                    new,
                    table: Some(table),
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }

    /// Move one of the Compare tab's pickers, and read the pair it lands on.
    pub(super) fn step_compare(&mut self, picker: Picker, delta: i32, cx: &mut Context<Self>) {
        if self.compare.step(&self.snapshots, picker, delta) {
            self.start_compare(cx);
        } else {
            cx.notify();
        }
    }

    /// Point the Saves pane at the selected save. Leaving the tab and coming back keeps what was
    /// read; selecting another save re-reads it.
    pub(super) fn start_saves(&mut self, cx: &mut Context<Self>) {
        if self.view != View::Saves {
            return;
        }
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let save = entry.path.clone();
        let date = entry.info.as_ref().and_then(|info| info.game_date);
        if !self.saves_pane.begin(&save, date, &backup::root()) {
            return;
        }
        self.read_backup_folder(cx);
        let listing = self.prunable();
        self.saves_pane.take_prunable(listing);
        cx.notify();
    }

    /// Read the selected save's backup folder. A directory read of a handful of files, so it
    /// runs here; the copy that fills the folder takes a worker thread.
    pub(super) fn read_backup_folder(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let save = entry.path.clone();
        let root = backup::root();
        let listing = backup::list_save(&save, &root).map_err(|error| error.to_string());
        self.saves_pane.folder(listing, &root);
        cx.notify();
    }

    /// The snapshots a prune would delete, counted by the store. The catalog is opened read-only
    /// so a mistyped path cannot be made into an empty catalog by counting it.
    pub(super) fn prunable(&self) -> Result<Vec<Snapshot>, String> {
        fm_store::Catalog::open_read_only(&self.catalog_path)
            .and_then(|catalog| catalog.prunable(saves_view::PRUNE_KEEP, None))
            .map_err(|error| error.to_string())
    }

    /// Take a copy of the selected save. A save is 70–160 MB, so the copy runs on a worker and
    /// the window keeps working while it is written.
    pub(super) fn start_backup(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        if self.saves_pane.backup_action().running() {
            return;
        }
        let save = entry.path.clone();
        let sender = self.sender.clone();
        self.saves_pane.backing_up();
        println!("fm-scoutr: backing up {}", save.display());
        thread::spawn(move || {
            let started = Instant::now();
            let root = backup::root();
            let event = match backup::backup(&save, &root, backup::DEFAULT_KEEP) {
                Ok((made, evicted)) => Worker::Backed {
                    save,
                    made,
                    evicted,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::BackupFailed {
                    save,
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }

    /// A click on one copy's Restore. A copy older than the save opens the pane's question rather
    /// than replacing anything, so the reader is the one who decides to lose the games since.
    pub(super) fn restore_backup(&mut self, backup: PathBuf, cx: &mut Context<Self>) {
        if self.saves_pane.restore_action().running() {
            return;
        }
        let Some(copy) = self.saves_pane.backup_at(&backup).cloned() else {
            return;
        };
        match saves_view::restore_step(self.saves_pane.save_date(), &copy) {
            saves_view::Step::Apply => self.start_restore(backup, false, cx),
            saves_view::Step::Confirm(confirm) => {
                self.saves_pane.ask(confirm);
                cx.notify();
            }
        }
    }

    /// Put one copy back over the selected save. The store guards the replacement, and `force`
    /// is only ever the reader's answer to the pane's question.
    pub(super) fn start_restore(&mut self, backup: PathBuf, force: bool, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        if self.saves_pane.restore_action().running() {
            return;
        }
        let save = entry.path.clone();
        let root = backup::root();
        let sender = self.sender.clone();
        self.saves_pane.restoring();
        println!(
            "fm-scoutr: restoring {} over {}{}",
            backup.display(),
            save.display(),
            if force { " (forced)" } else { "" }
        );
        thread::spawn(move || {
            let started = Instant::now();
            let event = match backup::restore(&backup, &save, &root, force) {
                Ok(_) => Worker::Restored {
                    save,
                    backup,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::RestoreFailed {
                    save,
                    backup,
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }

    /// Prune the catalog: delete the snapshots beyond the newest few of each save, then vacuum
    /// the file, which can be a gigabyte, so it runs on a worker. The button is only enabled when
    /// the pane listed something to delete, and that listing had to open the catalog.
    pub(super) fn start_prune(&mut self, cx: &mut Context<Self>) {
        if self.saves_pane.prune_action().running() {
            return;
        }
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        self.saves_pane.pruning();
        println!("fm-scoutr: pruning the catalog at {}", path.display());
        thread::spawn(move || {
            let started = Instant::now();
            let bytes = |path: &Path| {
                std::fs::metadata(path)
                    .map(|meta| meta.len())
                    .unwrap_or_default()
            };
            let before = bytes(&path);
            let event = match fm_store::Catalog::open(&path)
                .and_then(|mut catalog| catalog.prune(saves_view::PRUNE_KEEP))
            {
                Ok(snapshots) => Worker::Pruned {
                    snapshots,
                    before,
                    after: bytes(&path),
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::PruneFailed(error.to_string()),
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }

    /// The dry run: the query a prune acts on, counted again and reported, with nothing deleted.
    pub(super) fn start_prune_dry_run(&mut self, cx: &mut Context<Self>) {
        let listing = self.prunable();
        let line = self.saves_pane.dry_run(listing);
        println!("fm-scoutr: {line}");
        cx.notify();
    }

    /// Point the Tables pane at the selected save and read the table its picker marks, out of
    /// the save file itself. Decoding a big table costs a second and the history table several,
    /// so the read always runs on a worker and the pane keeps its rows between visits.
    pub(super) fn start_tables(&mut self, cx: &mut Context<Self>) {
        if self.view != View::Tables {
            return;
        }
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let save = entry.path.clone();
        // The save's own in-game year is the season the history table opens on, which is the
        // season a reader of this save is in.
        let year = entry
            .info
            .as_ref()
            .and_then(|info| info.game_date)
            .map(|date| date.year);
        self.tables.begin(&save, year);
        let Some(table) = self.tables.pending() else {
            return;
        };
        self.read_table(table, &save, cx);
    }

    /// Read one table of one save, capped at the rows the pane can show and narrowed to the
    /// season the pane picked where the table carries one.
    pub(super) fn read_table(&mut self, table: &'static str, save: &Path, cx: &mut Context<Self>) {
        self.tables.reading(table);
        let season = self.tables.season();
        // The seasons of the one table that has them are walked once per save, by the same
        // worker that reads the table: one container opened, and the picker fills in while the
        // read runs rather than after it.
        let walk = self.tables.needs_seasons();
        let save = save.to_path_buf();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let read = fm_core::SaveFile::open(&save).and_then(|opened| {
                if walk {
                    let walking = Instant::now();
                    let years = opened.seasons(table);
                    let ms = walking.elapsed().as_secs_f64() * 1000.0;
                    let years = match years {
                        Ok(years) => years,
                        Err(error) => {
                            println!(
                                "fm-scoutr: walking the seasons of {} failed: {error}",
                                save.display()
                            );
                            // An archive that cannot be walked is not walked again for every
                            // click of the picker: the picker keeps the save's own year.
                            Vec::new()
                        }
                    };
                    let _ = sender.send(Worker::Seasons {
                        save: save.clone(),
                        years,
                        ms,
                    });
                }
                opened.table_filtered(table, season, tables_view::ROW_CAP)
            });
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            let event = match read {
                Ok(Some(read)) => Worker::Table {
                    save,
                    table,
                    season,
                    rows: read.rows,
                    summary: read.summary,
                    ms,
                },
                Ok(None) => Worker::TableFailed {
                    save,
                    table,
                    error: format!("{table} is not a table this reader decodes"),
                },
                Err(error) => Worker::TableFailed {
                    save,
                    table,
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }

    /// Move the Tables pane's picker, and read the table it lands on.
    pub(super) fn pick_table(&mut self, table: &'static str, cx: &mut Context<Self>) {
        let Some(picked) = self.tables.pick(table) else {
            cx.notify();
            return;
        };
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let save = entry.path.clone();
        self.read_table(picked, &save, cx);
    }

    /// Narrow the history table to one season, or to all of them, and read it again. The other
    /// tables hold no season, so the pane never offers this for them.
    pub(super) fn pick_season(&mut self, season: Option<u16>, cx: &mut Context<Self>) {
        if !self.tables.pick_season(season) {
            cx.notify();
            return;
        }
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let save = entry.path.clone();
        let table = self.tables.table();
        self.read_table(table, &save, cx);
    }

    /// Open one row's detail, or close it when it is the row already open.
    pub(super) fn select_table_row(&mut self, index: usize, cx: &mut Context<Self>) {
        self.tables.select_row(index);
        cx.notify();
    }

    /// Order the Tables list by one of the fields its lines lead with. The pane keeps the
    /// order; this only turns the click into one.
    pub(super) fn sort_table_rows(&mut self, column: usize, cx: &mut Context<Self>) {
        self.tables.sort_by(column);
        cx.notify();
    }

    /// Read the squad of the club the save's human manager runs, off the UI thread.
    ///
    /// Two reads, both from the save file: `managed-clubs` names the club (one row), and
    /// `players::read_club` writes that club's rows and nobody else's. The decode is what the
    /// players table pays either way; writing 107 lines instead of 77,205 is what the club
    /// filter buys.
    pub(super) fn start_squad(&mut self, cx: &mut Context<Self>) {
        if self.view != View::Squad {
            return;
        }
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let save = entry.path.clone();
        // A club picked in another save does not follow the selection.
        if self.squad.chosen_uid().is_some() && self.squad.chosen_for(&save).is_none() {
            self.squad.choose(None);
        }
        if !self.squad.begin(&save) {
            return;
        }
        let picked = self
            .squad
            .chosen_for(&save)
            .map(|chosen| (chosen.club_uid, chosen.name.clone()));
        let chosen = picked.as_ref().map(|(uid, _)| *uid);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let read = fm_core::SaveFile::open(&save).and_then(|opened| {
                let (container, info) = (opened.container(), opened.info());
                let club = match picked {
                    Some(picked) => Some(picked),
                    None => opened
                        .table_limited("managed-clubs", 1)?
                        .as_ref()
                        .and_then(|read| read.rows.first())
                        .and_then(|row| squad_view::club(row)),
                };
                let Some((club_uid, club_name)) = club else {
                    return Ok((None, Vec::new(), String::new()));
                };
                let started = Instant::now();
                let json = fm_core::players::read_club(&container, &info, club_uid)?;
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                let rows = squad_view::rows(&json);
                let summary = squad_view::summary(rows.len(), &club_name, club_uid, ms);
                Ok((Some(club_name), rows, summary))
            });
            let event = match read {
                Ok((club, rows, summary)) => Worker::Squad {
                    save,
                    chosen,
                    club,
                    rows,
                    summary,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::SquadFailed {
                    save,
                    chosen,
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }

    /// Show the squad of a club picked in the Clubs tab, through the same Squad view and the
    /// same `players::read_club` read as the manager's own.
    pub(super) fn show_club_squad(&mut self, club_uid: u32, name: String, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let save = entry.path.clone();
        self.squad.choose(Some(squad_view::Chosen {
            save,
            club_uid,
            name,
        }));
        self.set_view(View::Squad, cx);
    }

    /// A click on a Clubs or Staff row: a club opens its squad.
    pub(super) fn catalog_row_clicked(
        &mut self,
        row: fm_store::CatalogRow,
        cx: &mut Context<Self>,
    ) {
        if self.view == View::Catalog(fm_store::View::Clubs) {
            self.open_club_profile(row, cx);
        } else if self.view == View::Catalog(fm_store::View::Staff) {
            self.open_staff_profile(row, cx);
        }
    }

    pub(super) fn open_club_profile(&mut self, row: fm_store::CatalogRow, cx: &mut Context<Self>) {
        let Some(save_id) = self.selected_snapshot_id() else {
            return;
        };
        let uid = row.uid;
        let name = row
            .cells
            .first()
            .cloned()
            .flatten()
            .unwrap_or_else(|| format!("Club {uid}"));
        self.club_profile = Some(ClubProfile::opening(save_id, uid, name));
        cx.notify();
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| {
                    let json = catalog.club_profile(save_id, uid)?;
                    let names = crate::nations::for_snapshot(&catalog, save_id)?;
                    Ok(json.map(|json| crate::nations::profile_json(json, &names)))
                })
                .map_err(|error| error.to_string());
            let _ = sender.send(Worker::ClubProfile {
                save_id,
                uid,
                result,
            });
        });
    }

    pub(super) fn close_club_profile(&mut self, cx: &mut Context<Self>) {
        self.club_profile = None;
        cx.notify();
    }

    /// Open the read-only staff drawer on a row and read that staff member's archived row on a
    /// worker; only the read for the drawer still open is shown.
    pub(super) fn open_staff_profile(&mut self, row: fm_store::CatalogRow, cx: &mut Context<Self>) {
        let Some(save_id) = self.selected_snapshot_id() else {
            return;
        };
        let uid = row.uid;
        let name = row
            .cells
            .first()
            .cloned()
            .flatten()
            .unwrap_or_else(|| format!("Unnamed staff member {uid}"));
        self.staff_profile = Some(StaffProfile::opening(save_id, uid, name));
        cx.notify();
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| {
                    let json = catalog.staff_profile(save_id, uid)?;
                    let names = crate::nations::for_snapshot(&catalog, save_id)?;
                    Ok(json.map(|json| crate::nations::profile_json(json, &names)))
                })
                .map_err(|error| error.to_string());
            let _ = sender.send(Worker::StaffProfile {
                save_id,
                uid,
                result,
            });
        });
    }

    /// Close the staff drawer, leaving the table where it was.
    pub(super) fn close_staff_profile(&mut self, cx: &mut Context<Self>) {
        self.staff_profile = None;
        cx.notify();
    }

    /// Go back from a picked club to the squad the save's human manager runs.
    pub(super) fn show_own_squad(&mut self, cx: &mut Context<Self>) {
        self.squad.choose(None);
        self.start_squad(cx);
    }
}
