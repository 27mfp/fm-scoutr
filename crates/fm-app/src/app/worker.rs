//! What the worker threads report, and the one place the window applies it.

use super::*;

/// How often the window looks for work finished on another thread. Fast enough that each
/// imported table's progress line appears as it lands, cheap enough to cost nothing while idle.
pub(super) const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(40);

/// What a worker thread reports to the window.
pub(super) enum Worker {
    Graphics(Graphics),
    Save(SaveEntry),
    SavesDone {
        count: usize,
        ms: f64,
    },
    Snapshots(Vec<Snapshot>),
    SnapshotsFailed(String),
    Import(Progress),
    Imported(Snapshot),
    ImportFailed(String),
    NameMatches {
        request: u64,
        result: Result<HashSet<i64>, String>,
    },
    Players {
        save_id: i64,
        rows: Vec<PlayerRow>,
        ms: f64,
    },
    PlayersFailed {
        save_id: i64,
        error: String,
    },
    PlayerProfile {
        save_id: i64,
        ordinal: i64,
        uid: i64,
        result: Result<Option<String>, String>,
    },
    /// One player's season history, `None` when the snapshot has no history table.
    PlayerHistory {
        save_id: i64,
        uid: i64,
        result: Result<Option<Vec<super::player_profile_data::SeasonLine>>, String>,
    },
    /// The human manager's club in the selected save; read independently of catalog imports.
    ManagedClub {
        save: PathBuf,
        modified: Option<SystemTime>,
        result: Result<Option<(u32, String)>, String>,
    },
    CatalogRows {
        view: CatalogView,
        save_id: i64,
        table: CatalogTable,
        ms: f64,
    },
    CatalogRowsFailed {
        view: CatalogView,
        save_id: i64,
        error: String,
    },
    ClubProfile {
        save_id: i64,
        uid: i64,
        result: Result<Option<String>, String>,
    },
    StaffProfile {
        save_id: i64,
        uid: i64,
        result: Result<Option<String>, String>,
    },
    Compared {
        old: i64,
        new: i64,
        read: CompareRead,
        ms: f64,
    },
    CompareFailed {
        old: i64,
        new: i64,
        /// The table whose keys were being read, when the failure was a key read.
        table: Option<&'static str>,
        error: String,
    },
    /// The save list as a watcher found it: the whole list, because a file may have appeared,
    /// gone, or been written again since the list the window holds was read.
    SaveList {
        entries: Vec<SaveEntry>,
        chosen_folder: bool,
    },
    /// The stamps changed: the window runs the cached discovery itself, with the entries it
    /// already holds, so a save it did not touch is not read again.
    SaveFoldersChanged,
    /// Moving a source .fm file to Trash never deletes catalog snapshots or backups.
    SaveRemoved {
        path: PathBuf,
    },
    SaveRemoveFailed {
        path: PathBuf,
        error: String,
    },
    /// The squad of the club the save's human manager runs, read out of the save file.
    Squad {
        save: PathBuf,
        /// The club picked from Clubs the read was for, `None` for the manager's own.
        chosen: Option<u32>,
        club: Option<String>,
        rows: Vec<squad_view::SquadRow>,
        summary: String,
        ms: f64,
    },
    SquadFailed {
        /// The club picked from Clubs the read was for, `None` for the manager's own.
        chosen: Option<u32>,
        save: PathBuf,
        error: String,
    },
    /// One table of a save, read out of the save file rather than the catalog. `save` is the
    /// path the read was started for, so an outcome that arrives after the reader picked
    /// another save is only logged.
    Table {
        save: PathBuf,
        table: &'static str,
        /// The season the read was narrowed to, so a read of a season the reader has left is
        /// only logged rather than shown.
        season: Option<u16>,
        rows: Vec<String>,
        summary: String,
        ms: f64,
    },
    TableFailed {
        save: PathBuf,
        table: &'static str,
        error: String,
    },
    /// The seasons the save's history table holds, walked out of the archive without reading a
    /// row of it, so the pane's season picker can offer them.
    Seasons {
        save: PathBuf,
        years: Vec<u16>,
        ms: f64,
    },
    /// A copy of the selected save was written. `save` is the path the run was started for, so
    /// an outcome that arrives after the reader picked another save is only logged.
    Backed {
        save: PathBuf,
        made: Backup,
        evicted: Vec<PathBuf>,
        ms: f64,
    },
    BackupFailed {
        save: PathBuf,
        error: String,
    },
    Restored {
        save: PathBuf,
        backup: PathBuf,
        ms: f64,
    },
    RestoreFailed {
        save: PathBuf,
        backup: PathBuf,
        error: String,
    },
    /// The catalog was pruned, and its own file size before and after the vacuum.
    Pruned {
        snapshots: Vec<Snapshot>,
        before: u64,
        after: u64,
        ms: f64,
    },
    PruneFailed(String),
    /// A staged player edit wrote a verified copy, or the journal could not be applied.
    PlayerEditApplied {
        uid: u32,
        result: Result<EditOutcome, String>,
    },
    PlayerEditUndone {
        uid: u32,
        result: Result<EditOutcome, String>,
    },
    /// A bulk preset wrote a verified copy.
    BulkApplied {
        save: PathBuf,
        result: Result<EditOutcome, String>,
    },
    BulkUndone {
        save: PathBuf,
        result: Result<EditOutcome, String>,
    },
    /// A running apply reached another step.
    EditPhase {
        target: EditTarget,
        phase: fm_core::patch::Phase,
    },
}

/// Which running apply a phase belongs to, so a phase from an edit the window has moved on from
/// is dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EditTarget {
    Bulk(PathBuf),
    Player(u32),
}

impl FmScoutr {
    /// Drain worker events every poll interval for as long as the window exists.
    pub(super) fn start_polling(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                gpui::Timer::after(POLL_INTERVAL).await;
                let alive = this.update(cx, |this, cx| {
                    let events: Vec<Worker> = this.events.try_iter().collect();
                    if !events.is_empty() {
                        this.apply(events, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn apply(&mut self, events: Vec<Worker>, cx: &mut Context<Self>) {
        for event in events {
            match event {
                Worker::Graphics(graphics) => {
                    println!("fm-scoutr: graphics ready: {}", graphics.summary());
                    self.graphics = Rc::new(graphics);
                    self.graphics_ready = true;
                    if let Some(table) = self.table.clone() {
                        let graphics = self.graphics.clone();
                        table.update(cx, |state, cx| {
                            state.delegate_mut().set_graphics(graphics);
                            // Redraw artwork without resetting user-resized column widths.
                            cx.notify();
                        });
                    }
                    if let Some(table) = self.catalog_table.clone() {
                        let graphics = self.graphics.clone();
                        table.update(cx, |state, cx| {
                            state.delegate_mut().set_graphics(graphics);
                            cx.notify();
                        });
                    }
                    cx.notify();
                }
                Worker::Save(entry) => {
                    // An initial scanner may finish reading just as the file is moved to Trash.
                    if !entry.path.is_file() {
                        continue;
                    }
                    if self.saves.is_empty() {
                        println!(
                            "fm-scoutr: first save listed {:.1} ms after launch: {}",
                            self.started.elapsed().as_secs_f64() * 1000.0,
                            saves::describe(&entry)
                        );
                    }
                    self.saves.push(entry);
                }
                Worker::SaveFoldersChanged => {
                    self.refresh_saves(cx);
                }
                Worker::SaveList {
                    entries,
                    chosen_folder,
                } => {
                    if chosen_folder {
                        self.save_folder_pending = false;
                    }
                    // The selection follows its file: a save that is still there stays selected
                    // even if the list around it was reordered or grew.
                    let selected = self.selected_entry().map(|entry| entry.path.clone());
                    println!(
                        "fm-scoutr: save folders changed: {} saves{}",
                        entries.len(),
                        selected
                            .as_ref()
                            .map(|path| format!(", holding the selection {}", path.display()))
                            .unwrap_or_default()
                    );
                    // A watcher can report an already-in-flight scan after removal. Checking
                    // existence here prevents a file already in Trash from reappearing.
                    self.saves = entries
                        .into_iter()
                        .filter(|entry| entry.path.is_file())
                        .collect();
                    self.selected = selected
                        .and_then(|path| self.saves.iter().position(|entry| entry.path == path));
                    if self.selected.is_none() && !self.saves.is_empty() {
                        self.select(0, cx);
                        continue;
                    }
                    self.refresh_save_time();
                    self.start_managed_club(cx);
                    self.maybe_auto_import(cx);
                    self.load_selected_snapshot();
                    self.load_catalog_rows();
                    self.refilter(cx);
                    self.start_saves(cx);
                    self.start_tables(cx);
                    self.start_compare(cx);
                    self.start_squad(cx);
                    cx.notify();
                }
                Worker::SaveRemoved { path } => {
                    if self.remove_running.as_ref() != Some(&path) {
                        continue;
                    }
                    self.remove_running = None;
                    self.remove_pending = None;
                    let selected_path = self.selected_entry().map(|entry| entry.path.clone());
                    let old_index = self.saves.iter().position(|entry| entry.path == path);
                    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.remove_message = Some(Ok(format!(
                        "{file_name} moved to Trash. Imported snapshots and backups were kept."
                    )));
                    self.saves.retain(|entry| entry.path != path);
                    if selected_path.as_ref() == Some(&path) || selected_path.is_none() {
                        self.selected = None;
                        if !self.saves.is_empty() {
                            self.select(old_index.unwrap_or(0).min(self.saves.len() - 1), cx);
                        } else {
                            self.clear_players();
                            self.clear_catalog();
                            self.start_managed_club(cx);
                            self.saves_pane = SavesView::new();
                            self.tables = TablesView::new();
                        }
                    } else {
                        self.selected = selected_path
                            .and_then(|old| self.saves.iter().position(|entry| entry.path == old));
                    }
                    cx.notify();
                }
                Worker::SaveRemoveFailed { path, error } => {
                    if self.remove_running.as_ref() != Some(&path) {
                        continue;
                    }
                    self.remove_running = None;
                    self.remove_pending = None;
                    self.remove_message = Some(Err(error));
                    cx.notify();
                }
                Worker::SavesDone { count, ms } => {
                    self.scanning = false;
                    if self.rescan_pending {
                        self.rescan_pending = false;
                        self.refresh_saves(cx);
                    }
                    println!(
                        "fm-scoutr: save list ready {:.1} ms after launch ({count} saves; discovery took {ms:.1} ms)",
                        self.started.elapsed().as_secs_f64() * 1000.0
                    );
                    if self.selected.is_none() {
                        // Discovery may finish while the reader is already in Settings.
                        // An automatic first selection is not navigation and must not
                        // close the settings screen under the user's pointer.
                        let showing_settings = self.show_settings;
                        self.select(0, cx);
                        self.show_settings = showing_settings;
                    }
                }
                Worker::Snapshots(snapshots) => {
                    self.snapshots = snapshots;
                    // An import or a prune changes what a prune would take.
                    if self.view == View::Saves {
                        let listing = self.prunable();
                        self.saves_pane.take_prunable(listing);
                    }
                    if self.selected.is_some() {
                        self.load_selected_snapshot();
                        // A prune can delete the snapshot a browsable view is showing, which
                        // arrives here as a snapshot list it is no longer in.
                        self.load_catalog_rows();
                    }
                    self.start_compare(cx);
                    self.start_squad(cx);
                    self.maybe_auto_import(cx);
                }
                Worker::SnapshotsFailed(error) => self.catalog_error = Some(error),
                Worker::Import(progress) => {
                    if let Some(import) = self.import.as_mut() {
                        import.completed = progress.completed;
                        import.total = progress.total;
                        import.table = progress.table.to_owned();
                        import.rows = progress.rows;
                        import.lines.push(format!(
                            "{}/{}  {}  {} rows  {:.2} s",
                            progress.completed,
                            progress.total,
                            progress.table,
                            progress.rows,
                            progress.seconds
                        ));
                        if import.lines.len() > 8 {
                            import.lines.remove(0);
                        }
                    }
                }
                Worker::Imported(snapshot) => {
                    println!(
                        "fm-scoutr: imported {} as snapshot {} {:.1} ms after launch",
                        snapshot.save_name,
                        snapshot.id,
                        self.started.elapsed().as_secs_f64() * 1000.0
                    );
                    self.import = None;
                    self.catalog_error = None;
                    self.snapshots.retain(|known| known.id != snapshot.id);
                    self.snapshots.push(snapshot);
                    // Newest first, as the catalog lists them: the selected save resolves to the
                    // first snapshot imported from its file, which must be the re-import.
                    self.snapshots.sort_by(|a, b| b.id.cmp(&a.id));
                    // The file can have been written while the import ran, which is a re-import
                    // the identity area should say is due again.
                    self.refresh_save_time();
                    self.auto_import_attempt = self
                        .selected_entry()
                        .map(|entry| (entry.path.clone(), entry.modified));
                    self.load_selected_snapshot();
                    // An open Clubs or Staff tab has no rows for the committed snapshot yet.
                    self.load_catalog_rows();
                    self.start_compare(cx);
                    self.start_squad(cx);
                }
                Worker::ImportFailed(error) => {
                    println!("fm-scoutr: import failed: {error}");
                    if let Some(import) = self.import.as_mut() {
                        import.error = Some(error);
                    }
                }
                Worker::NameMatches { request, result } => {
                    if let Some(search) = self
                        .name_search
                        .as_mut()
                        .filter(|search| search.request == request)
                    {
                        search.matches = Some(match result {
                            Ok(uids) => uids,
                            Err(error) => {
                                self.search_error =
                                    Some(format!("the name search failed: {error}"));
                                HashSet::new()
                            }
                        });
                        self.refilter(cx);
                    }
                }
                Worker::Players { save_id, rows, ms } => {
                    if Some(save_id) == self.selected_snapshot_id() {
                        println!(
                            "fm-scoutr: {} player rows read from snapshot {save_id} in {ms:.0} ms",
                            rows.len()
                        );
                        self.players = Rc::new(rows.into_iter().map(PlayerView::new).collect());
                        self.person_uids = self
                            .players
                            .iter()
                            .filter_map(|player| {
                                player.row.unique_id.map(|unique| (player.row.uid, unique))
                            })
                            .collect();
                        self.table = None;
                        self.player_table_subscription = None;
                        self.players_state = LoadState::Ready;
                        self.refilter(cx);
                    }
                }
                Worker::PlayersFailed { save_id, error } => {
                    println!("fm-scoutr: reading snapshot {save_id} failed: {error}");
                    if Some(save_id) == self.selected_snapshot_id() {
                        self.players_state = LoadState::Failed(error);
                    }
                }
                Worker::PlayerProfile {
                    save_id,
                    ordinal,
                    uid,
                    result,
                } => {
                    if self.selected_snapshot_id() != Some(save_id) {
                        continue;
                    }
                    if let Some(profile) = self.player_profile.as_mut()
                        && (profile.save_id, profile.ordinal, profile.row.uid)
                            == (save_id, ordinal, uid)
                        && matches!(profile.detail, PlayerProfileLoad::Loading)
                    {
                        profile.detail = match result {
                            Ok(Some(json)) => PlayerProfileLoad::Ready(json),
                            Ok(None) => PlayerProfileLoad::Failed(
                                "This player no longer exists in the imported snapshot.".into(),
                            ),
                            Err(error) => PlayerProfileLoad::Failed(error),
                        };
                        cx.notify();
                    }
                }
                Worker::PlayerHistory {
                    save_id,
                    uid,
                    result,
                } => {
                    // A reply for another snapshot or player, or one already answered, is late:
                    // the reader has moved on, and it must not fill the drawer now shown.
                    if self.selected_snapshot_id() != Some(save_id) {
                        continue;
                    }
                    if let Some(history) = self.player_history.as_mut()
                        && (history.save_id, history.uid) == (save_id, uid)
                        && matches!(history.load, HistoryLoad::Loading)
                    {
                        history.load = match result {
                            Ok(Some(lines)) => HistoryLoad::Ready(lines),
                            Ok(None) => HistoryLoad::NotImported,
                            Err(error) => HistoryLoad::Failed(error),
                        };
                        cx.notify();
                    }
                }
                Worker::ManagedClub {
                    save,
                    modified,
                    result,
                } => {
                    // The reader can finish after a save switch or after the game rewrote
                    // this same path; only the latest requested file revision is relevant.
                    if self.managed_club_source.as_ref() != Some(&(save.clone(), modified))
                        || self.selected_entry().is_none_or(|entry| entry.path != save)
                    {
                        continue;
                    }
                    self.managed_club = match result {
                        Ok(club) => club,
                        Err(error) => {
                            println!(
                                "fm-scoutr: managed club unavailable for {}: {error}",
                                save.display()
                            );
                            None
                        }
                    };
                    self.update_my_club_highlight(cx);
                    if matches!(self.players_state, LoadState::Ready) {
                        self.refilter(cx);
                    }
                }
                Worker::CatalogRows {
                    view,
                    save_id,
                    table,
                    ms,
                } => {
                    if Some(save_id) == self.selected_snapshot_id()
                        && self.catalog_loaded == Some((save_id, view))
                    {
                        println!(
                            "fm-scoutr: {} rows of {} read from snapshot {save_id} in {ms:.0} ms",
                            table.rows.len(),
                            view
                        );
                        self.catalog_headers = table.headers;
                        self.catalog_rows = Rc::new(table.rows);
                        self.catalog_table = None;
                        self.catalog_state = LoadState::Ready;
                        self.refilter(cx);
                    }
                }
                Worker::CatalogRowsFailed {
                    view,
                    save_id,
                    error,
                } => {
                    println!("fm-scoutr: reading {view} of snapshot {save_id} failed: {error}");
                    if Some(save_id) == self.selected_snapshot_id()
                        && self.catalog_loaded == Some((save_id, view))
                    {
                        self.catalog_state = LoadState::Failed(error);
                    }
                }
                Worker::ClubProfile {
                    save_id,
                    uid,
                    result,
                } => {
                    if let Some(profile) = self.club_profile.as_mut()
                        && profile.finish(save_id, uid, result)
                    {
                        cx.notify();
                    }
                }
                Worker::StaffProfile {
                    save_id,
                    uid,
                    result,
                } => {
                    if let Some(profile) = self.staff_profile.as_mut()
                        && profile.finish(save_id, uid, result)
                    {
                        cx.notify();
                    }
                }
                Worker::Compared { old, new, read, ms } => {
                    match &read {
                        CompareRead::Tables(diff) => println!(
                            "fm-scoutr: compared snapshots {old} and {new} in {ms:.0} ms: {} tables differ",
                            compare_view::changed_tables(diff)
                        ),
                        CompareRead::Keys { table, lines } => println!(
                            "fm-scoutr: {} differing {table} keys of snapshots {old} and {new} read in {ms:.0} ms",
                            lines.len()
                        ),
                    }
                    self.compare.finish(old, new, read);
                }
                Worker::CompareFailed {
                    old,
                    new,
                    table,
                    error,
                } => {
                    match table {
                        Some(table) => println!(
                            "fm-scoutr: reading the differing {table} keys of snapshots {old} and {new} failed: {error}"
                        ),
                        None => println!(
                            "fm-scoutr: comparing snapshots {old} and {new} failed: {error}"
                        ),
                    }
                    self.compare.failed(old, new, table, error);
                }
                Worker::Squad {
                    save,
                    chosen,
                    club,
                    rows,
                    summary,
                    ms,
                } => {
                    if !self.squad.wants(chosen) {
                        continue;
                    }
                    println!(
                        "fm-scoutr: read {} players of {} from {} in {ms:.0} ms: {summary}",
                        rows.len(),
                        club.as_deref().unwrap_or("no named club"),
                        save.display()
                    );
                    self.squad.finish(&save, club, rows, summary);
                }
                Worker::SquadFailed {
                    save,
                    chosen,
                    error,
                } => {
                    if !self.squad.wants(chosen) {
                        continue;
                    }
                    println!(
                        "fm-scoutr: reading the squad from {} failed: {error}",
                        save.display()
                    );
                    self.squad.failed(&save, error);
                }
                Worker::Table {
                    save,
                    table,
                    season,
                    rows,
                    summary,
                    ms,
                } => {
                    println!(
                        "fm-scoutr: read {table} from {} in {ms:.0} ms: {summary}",
                        save.display()
                    );
                    self.tables.finish(&save, table, season, rows, summary);
                }
                Worker::Seasons { save, years, ms } => {
                    println!(
                        "fm-scoutr: {} seasons of {} from {} in {ms:.0} ms: {years:?}",
                        years.len(),
                        tables_view::SEASON_TABLE,
                        save.display()
                    );
                    self.tables.take_seasons(&save, years);
                }
                Worker::TableFailed { save, table, error } => {
                    println!(
                        "fm-scoutr: reading {table} from {} failed: {error}",
                        save.display()
                    );
                    self.tables.failed(&save, table, error);
                }
                Worker::Backed {
                    save,
                    made,
                    evicted,
                    ms,
                } => {
                    let line = self.saves_pane.backed_up(&save, made, evicted, ms);
                    println!("fm-scoutr: {line}");
                    // The folder gained a copy and may have lost its oldest, so it is read
                    // again rather than guessed at from the run's own report.
                    self.read_backup_folder(cx);
                }
                Worker::BackupFailed { save, error } => {
                    let line = self.saves_pane.backup_failed(&save, error);
                    println!("fm-scoutr: {line}");
                }
                Worker::Restored { save, backup, ms } => {
                    let line =
                        self.saves_pane
                            .restored(&save, &backup, ms, &self.display_preferences);
                    println!("fm-scoutr: {line}");
                    if self
                        .selected_entry()
                        .is_some_and(|entry| entry.path == save)
                    {
                        self.refresh_save_time();
                        self.start_managed_club(cx);
                    }
                }
                Worker::RestoreFailed {
                    save,
                    backup,
                    error,
                } => {
                    let line = self.saves_pane.restore_failed(&save, &backup, error);
                    println!("fm-scoutr: {line}");
                }
                Worker::Pruned {
                    snapshots,
                    before,
                    after,
                    ms,
                } => {
                    let line = self.saves_pane.pruned(snapshots, before, after, ms);
                    println!("fm-scoutr: {line}");
                    // A pruned snapshot changes which save the views can load, so the catalog's
                    // list is read again; that arm re-picks Compare's pair as well.
                    self.start_snapshots_scan();
                }
                Worker::PruneFailed(error) => {
                    let line = self.saves_pane.prune_failed(error);
                    println!("fm-scoutr: {line}");
                }
                Worker::PlayerEditApplied { uid, result } => {
                    self.player_edit_phase = None;
                    if let Some(edit) = self.player_edit.as_mut().filter(|edit| edit.uid == uid) {
                        edit.status = match result {
                            Ok(report) => {
                                println!(
                                    "fm-scoutr: wrote {} edit(s) to {} in {:.0} ms",
                                    report.edits,
                                    report.output.display(),
                                    report.ms
                                );
                                EditStatus::Applied {
                                    output: report.output,
                                    journal: report.journal,
                                    edits: report.edits,
                                }
                            }
                            Err(error) => {
                                println!("fm-scoutr: player edit failed: {error}");
                                EditStatus::Failed(error)
                            }
                        };
                    }
                    self.refresh_saves(cx);
                }
                Worker::PlayerEditUndone { uid, result } => {
                    if let Some(edit) = self.player_edit.as_mut().filter(|edit| edit.uid == uid) {
                        edit.status = match result {
                            Ok(report) => {
                                println!(
                                    "fm-scoutr: undid {} edit(s) into {} in {:.0} ms",
                                    report.edits,
                                    report.output.display(),
                                    report.ms
                                );
                                EditStatus::Undone {
                                    output: report.output,
                                }
                            }
                            Err(error) => EditStatus::Failed(error),
                        };
                    }
                    self.refresh_saves(cx);
                }
                Worker::EditPhase { target, phase } => match target {
                    EditTarget::Bulk(save) => {
                        if self.bulk_running && self.bulk_save.as_ref() == Some(&save) {
                            self.bulk_phase = Some(phase);
                        }
                    }
                    EditTarget::Player(uid) => {
                        let applying = self.player_edit.as_ref().is_some_and(|edit| {
                            edit.uid == uid && matches!(edit.status, EditStatus::Applying)
                        });
                        if applying {
                            self.player_edit_phase = Some((uid, phase));
                        }
                    }
                },
                Worker::BulkApplied { save, result } => {
                    self.bulk_running = false;
                    self.bulk_phase = None;
                    if self.bulk_save.as_ref() == Some(&save) {
                        match &result {
                            Ok(report) => println!(
                                "fm-scoutr: bulk edit wrote {} field(s) for {} player(s) to {} in {:.0} ms",
                                report.edits,
                                report.players,
                                report.output.display(),
                                report.ms
                            ),
                            Err(error) => println!("fm-scoutr: bulk edit failed: {error}"),
                        }
                        self.bulk_outcome = Some(result);
                        self.refresh_saves(cx);
                    }
                }
                Worker::BulkUndone { save, result } => {
                    self.bulk_running = false;
                    if self.bulk_save.as_ref() == Some(&save) {
                        self.bulk_outcome = Some(result);
                        self.refresh_saves(cx);
                    }
                }
            }
        }
        cx.notify();
    }
}
