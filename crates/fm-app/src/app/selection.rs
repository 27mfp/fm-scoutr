//! The save list and its selection: discovery, the folder watch, choosing a folder, the
//! managed club of the selected save and moving a save to the Trash.

use super::*;

/// How often the save folders are stamped, which is cheap enough to do while a reader works and
/// short enough that a save written in the game shows up while they are still looking at the window.
pub(super) const WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(3);

pub(super) struct SaveWatch {
    pub(super) folders: Sender<PathBuf>,
    pub(super) thread: thread::Thread,
}

impl FmScoutr {
    /// Look through the save folders again without restarting the window. The fresh list
    /// arrives as one `SaveList` event, so the selected save keeps its selection when it is
    /// still there, and the views reload only if it changed.
    pub(crate) fn refresh_saves(&mut self, cx: &mut Context<Self>) {
        if self.scanning {
            self.rescan_pending = true;
            return;
        }
        self.scanning = true;
        let sender = self.sender.clone();
        let started = self.started;
        let previous = self.saves.clone();
        thread::spawn(move || {
            let roots = saves::roots();
            saves::log_roots(&roots);
            let mut entries = Vec::new();
            saves::discover_cached(&roots, &previous, |entry| entries.push(entry));
            let count = entries.len();
            let _ = sender.send(Worker::SaveList {
                entries,
                chosen_folder: false,
            });
            let _ = sender.send(Worker::SavesDone {
                count,
                ms: started.elapsed().as_secs_f64() * 1000.0,
            });
        });
        cx.notify();
    }

    pub(super) fn start_save_scan(&mut self, roots: fn() -> Vec<PathBuf>) {
        let sender = self.sender.clone();
        let started = self.started;
        thread::spawn(move || {
            let roots = roots();
            saves::log_roots(&roots);
            let count = saves::discover(&roots, |entry| {
                let _ = sender.send(Worker::Save(entry));
            })
            .len();
            let _ = sender.send(Worker::SavesDone {
                count,
                ms: started.elapsed().as_secs_f64() * 1000.0,
            });
        });
    }

    /// Watch the save folders for a file that appeared, went, or was written again.
    ///
    /// The game writes a save whenever a reader saves, and a reader then has to restart the
    /// window to see it or to be told the file is newer than the snapshot it is showing. This
    /// thread compares a cheap stamp of the folder — path, size and write time, no container
    /// read — and only when it differs does it pay for the identity read that fills the list.
    /// The thread ends when the window's receiver is gone, which is what closing the window does.
    pub(super) fn start_save_watch(
        sender: Sender<Worker>,
        roots: fn() -> Vec<PathBuf>,
    ) -> SaveWatch {
        let (folders, requests) = mpsc::channel::<PathBuf>();
        let watch = thread::spawn(move || {
            let mut known = saves::stamps(&roots());
            let mut session_folder = None;
            loop {
                // Choosing a folder wakes the watcher and gets a reply even if nothing is found.
                thread::park_timeout(WATCH_INTERVAL);
                let chosen_folder = match requests.try_recv() {
                    Ok(folder) => {
                        session_folder = Some(folder);
                        true
                    }
                    Err(mpsc::TryRecvError::Empty) => false,
                    Err(mpsc::TryRecvError::Disconnected) => break,
                };
                let mut roots = roots();
                roots.extend(session_folder.iter().cloned());
                if chosen_folder {
                    saves::log_roots(&roots);
                }
                let found = saves::stamps(&roots);
                if !chosen_folder && !saves::stamps_differ(&known, &found) {
                    continue;
                }
                known = found;
                // A folder the reader picked is scanned here and reported once, because the
                // pending marker and the chosen folder belong to that answer. An ordinary
                // change only signals, and the window reuses the entries it already holds.
                let sent = if chosen_folder {
                    let mut entries = Vec::new();
                    saves::discover(&roots, |entry| entries.push(entry));
                    sender.send(Worker::SaveList {
                        entries,
                        chosen_folder,
                    })
                } else {
                    sender.send(Worker::SaveFoldersChanged)
                };
                if sent.is_err() {
                    break;
                }
            }
        });
        SaveWatch {
            folders,
            thread: watch.thread().clone(),
        }
    }

    pub(super) fn choose_save_folder(&mut self, cx: &mut Context<Self>) {
        if self.save_folder_pending {
            return;
        }
        self.save_folder_pending = true;
        self.save_folder_error = None;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = prompt
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()))
                .map(|paths| paths.and_then(|paths| paths.into_iter().next()));
            let _ = this.update(cx, |this, cx| {
                this.save_folder_pending = false;
                match result {
                    Ok(Some(folder)) => this.scan_save_folder(folder),
                    Ok(None) => {}
                    Err(error) => {
                        this.save_folder_error =
                            Some(format!("Could not open the folder picker: {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn scan_save_folder(&mut self, folder: PathBuf) {
        if self.save_watch.folders.send(folder).is_ok() {
            self.save_folder_pending = true;
            self.save_watch.thread.unpark();
        } else {
            self.save_folder_error = Some(String::from("Could not scan the selected folder."));
        }
    }

    pub(super) fn selected_entry(&self) -> Option<&SaveEntry> {
        self.selected.and_then(|index| self.saves.get(index))
    }

    pub(super) fn selected_snapshot(&self) -> Option<&Snapshot> {
        let id = self.selected_snapshot_id()?;
        self.snapshots.iter().find(|snapshot| snapshot.id == id)
    }

    pub(super) fn selected_snapshot_id(&self) -> Option<i64> {
        let entry = self.selected_entry()?;
        let canonical = entry
            .path
            .canonicalize()
            .unwrap_or_else(|_| entry.path.clone());
        self.snapshots
            .iter()
            .find(|snapshot| {
                let source = Path::new(&snapshot.source);
                source == entry.path.as_path() || source == canonical.as_path()
            })
            .map(|snapshot| snapshot.id)
    }

    /// Re-read the selected save's file time, so a save the game wrote while this window was open
    /// shows as newer than the snapshot imported from it. Called when the list is read, when the
    /// reader picks a save, and when an import commits.
    pub(super) fn refresh_save_time(&mut self) {
        let Some(index) = self.selected else {
            return;
        };
        let Some(entry) = self.saves.get_mut(index) else {
            return;
        };
        entry.modified = saves::file_time(&entry.path);
    }

    pub(super) fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.saves.get(index).is_none() {
            return;
        }
        self.show_settings = false;
        self.remove_pending = None;
        self.selected = Some(index);
        self.auto_import_attempt = None;
        self.bulk_pending = None;
        self.bulk_outcome = None;
        self.bulk_confirm_borrowed = false;
        self.bulk_first_team_only = true;
        self.bulk_save = None;
        self.refresh_save_time();
        self.start_managed_club(cx);
        if let Some(entry) = self.saves.get(index) {
            // The identity read's cost, which the identity area no longer shows.
            println!(
                "fm-scoutr: showing {} · identity read in {:.1} ms",
                saves::describe(entry),
                entry.read_ms
            );
        }
        self.clear_players();
        self.clear_catalog();
        self.load_selected_snapshot();
        self.load_catalog_rows();
        self.start_saves(cx);
        self.start_tables(cx);
        self.start_compare(cx);
        self.start_squad(cx);
        self.refilter(cx);
        self.maybe_auto_import(cx);
        cx.notify();
    }

    /// Read only the human manager's club identity from the selected save. Never infer
    /// membership from display names: two clubs can have similar names, and a single club
    /// contains its senior and youth teams under the same stable club UID.
    pub(super) fn start_managed_club(&mut self, cx: &mut Context<Self>) {
        let source = self
            .selected_entry()
            .map(|entry| (entry.path.clone(), entry.modified));
        if self.managed_club_source == source {
            return;
        }
        self.managed_club_source = source.clone();
        self.managed_club = None;
        self.update_my_club_highlight(cx);
        let Some((save, modified)) = source else {
            return;
        };
        // Headless GPUI tests fabricate saves and inject worker results. Do not open the
        // reader's real FM files from a headless test that happens to scan this machine.
        #[cfg(test)]
        {
            let _ = (save, modified);
            return;
        }
        #[cfg(not(test))]
        {
            let sender = self.sender.clone();
            thread::spawn(move || {
                let result = (|| {
                    let opened = fm_core::SaveFile::open(&save)?;
                    let table = opened.table_limited("managed-clubs", 1)?;
                    Ok(table
                        .as_ref()
                        .and_then(|read| read.rows.first())
                        .and_then(|row| squad_view::club(row)))
                })()
                .map_err(|error: fm_core::Error| error.to_string());
                let _ = sender.send(Worker::ManagedClub {
                    save,
                    modified,
                    result,
                });
            });
        }
    }

    /// The managed club's gender (`0` = men's, `1` = women's), read from its players' rows in the
    /// loaded snapshot so Players can hide players at clubs of the other gender. A managed club
    /// with no loaded players has no gender, and the toggle is not shown.
    pub(super) fn managed_club_gender(&self) -> Option<i64> {
        let club_uid = i64::from(self.managed_club.as_ref()?.0);
        self.players
            .iter()
            .find(|player| player.row.club_uid == Some(club_uid))
            .and_then(|player| player.row.club_gender)
            .filter(|code| matches!(code, 0 | 1))
    }

    /// Change only the delegate's highlight, not the table state: column widths, sort order,
    /// viewport and filtering must stay exactly as the reader left them.
    pub(super) fn update_my_club_highlight(&mut self, cx: &mut Context<Self>) {
        let uid = self
            .managed_club
            .as_ref()
            .filter(|_| self.highlight_my_club)
            .map(|(uid, _)| *uid);
        if let Some(table) = self.table.clone() {
            table.update(cx, |state, cx| {
                state.delegate_mut().set_highlight_club(uid);
                cx.notify();
            });
        }
        if self.my_club_filter {
            self.refilter_players(cx);
        }
        cx.notify();
    }

    /// Confirmation captures the exact discovered file; never derive a deletion target from a
    /// row index after the watcher may have reordered it. The UI thread never does filesystem IO.
    pub(super) fn ask_remove_save(&mut self, cx: &mut Context<Self>) {
        if self.remove_running.is_some() || self.import_running() {
            return;
        }
        self.remove_pending = self.selected_entry().cloned();
        self.remove_message = None;
        cx.notify();
    }

    pub(super) fn start_remove_save(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.remove_pending.take() else {
            return;
        };
        if self.remove_running.is_some()
            || self.import_running()
            || self.saves_pane.backup_action().running()
            || self.saves_pane.restore_action().running()
            || self
                .selected_entry()
                .is_none_or(|selected| selected.path != entry.path)
        {
            cx.notify();
            return;
        }
        let path = entry.path.clone();
        self.remove_running = Some(path.clone());
        self.remove_message = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let event = match saves::move_to_trash(&entry) {
                Ok(()) => Worker::SaveRemoved { path },
                Err(error) => Worker::SaveRemoveFailed { path, error },
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }
}
