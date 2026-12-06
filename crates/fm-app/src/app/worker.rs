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
        nations: HashMap<i64, String>,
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
    /// Live game bridge probe completed.
    LiveProbed(fm_mcp::engine::LiveSnapshot),
    /// A Manage action finished on its worker thread.
    ManageActionDone(manage_view::ActionRun),
    /// Bridge/plugin installation doctor checks completed.
    DoctorDone(Vec<fm_mcp::setup::Check>),
    /// In-app BepInEx/FmAgent setup finished.
    SetupDone {
        dry_run: bool,
        result: Result<Vec<fm_mcp::setup::Step>, String>,
    },
    /// Persisted edit journals scanned from `<catalog_dir>/edits/`.
    EditJournals(Vec<manage_view::JournalItem>),
    /// A persisted edit journal undo completed from the Saves tab.
    JournalUndone {
        journal: PathBuf,
        result: Result<EditOutcome, String>,
    },
    /// Home Dashboard data read from the selected save.
    DashboardLoaded {
        save: PathBuf,
        result: Result<dashboard_view::DashboardData, String>,
    },
    /// Fixtures calendar read from the selected save.
    FixturesLoaded {
        save: PathBuf,
        club_name: Option<String>,
        upcoming: Vec<fixtures_view::FixtureRow>,
        played: Vec<fixtures_view::FixtureRow>,
        error: Option<String>,
    },
    /// Per-player match depth stats for a selected played fixture.
    FixtureMatchDepth {
        save: PathBuf,
        date: String,
        stats: Vec<fixtures_view::MatchPlayerStat>,
    },
    /// Multi-snapshot career progression for the open player.
    PlayerProgressionLoaded {
        career: String,
        uid: i64,
        result: Result<Vec<fm_store::PlayerProgressionPoint>, String>,
    },
    /// Active injuries and loaned-out player counts for the managed club.
    SquadExtraCounts {
        save: PathBuf,
        injured: usize,
        loaned_out: usize,
    },
    /// Asynchronous backup folder listing for one save.
    BackupFolder {
        save: PathBuf,
        root: PathBuf,
        listing: Result<Vec<backup::Backup>, String>,
    },
    /// Asynchronous count of catalog snapshots a prune would delete.
    Prunable(Result<Vec<Snapshot>, String>),
    /// Live shortlist imported from the game bridge.
    ShortlistImported {
        names: Result<Vec<String>, String>,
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
                    if this.display_preferences.auto_poll_live
                        && matches!(this.view, View::Manage | View::Home)
                        && !this.show_settings
                    {
                        this.live_poll_ticks = this.live_poll_ticks.wrapping_add(1);
                        if this.live_poll_ticks >= 125 {
                            this.live_poll_ticks = 0;
                            if !this.manage.probing_live && this.manage.running_action.is_none() {
                                this.probe_live_game(cx);
                            }
                        }
                    } else {
                        this.live_poll_ticks = 0;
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
                    for slot in [&self.clubs_catalog, &self.staff_catalog] {
                        if let Some(table) = slot.table.clone() {
                            let graphics = self.graphics.clone();
                            table.update(cx, |state, cx| {
                                state.delegate_mut().set_graphics(graphics);
                                cx.notify();
                            });
                        }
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
                        let index = saves_list::latest_save_index(&self.saves).unwrap_or(0);
                        self.select(index, cx);
                        continue;
                    }
                    self.refresh_save_time();
                    self.preload_save_tabs(cx);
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
                    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.remove_message = Some(Ok(format!(
                        "{file_name} moved to Trash. Imported snapshots and backups were kept."
                    )));
                    self.saves.retain(|entry| entry.path != path);
                    if selected_path.as_ref() == Some(&path) || selected_path.is_none() {
                        self.selected = None;
                        if !self.saves.is_empty() {
                            let index = saves_list::latest_save_index(&self.saves).unwrap_or(0);
                            self.select(index, cx);
                        } else {
                            self.clear_players();
                            self.clear_catalog();
                            self.preload_save_tabs(cx);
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
                    if self.selected.is_none() && !self.saves.is_empty() {
                        // Discovery may finish while the reader is already in Settings.
                        // An automatic first selection is not navigation and must not
                        // close the settings screen under the user's pointer.
                        let showing_settings = self.show_settings;
                        let index = saves_list::latest_save_index(&self.saves).unwrap_or(0);
                        self.select(index, cx);
                        self.show_settings = showing_settings;
                    }
                }
                Worker::Snapshots(snapshots) => {
                    self.snapshots = snapshots;
                    // An import or a prune changes what a prune would take.
                    self.start_prunable_scan();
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
                Worker::Players {
                    save_id,
                    rows,
                    nations,
                    ms,
                } => {
                    if Some(save_id) == self.selected_snapshot_id() {
                        println!(
                            "fm-scoutr: {} player rows read from snapshot {save_id} in {ms:.0} ms",
                            rows.len()
                        );
                        self.players = Rc::new(rows.into_iter().map(PlayerView::new).collect());
                        self.nations_map = Rc::new(nations);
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
                    if Some(save_id) == self.selected_snapshot_id() {
                        println!(
                            "fm-scoutr: {} rows of {} read from snapshot {save_id} in {ms:.0} ms",
                            table.rows.len(),
                            view
                        );
                        let len = table.rows.len();
                        let slot = self.catalog_mut(view);
                        slot.loaded_for = Some(save_id);
                        slot.headers = table.headers;
                        slot.rows = Rc::new(table.rows);
                        slot.visible = Rc::new((0..len as u32).collect());
                        slot.table = None;
                        slot.table_subscription = None;
                        slot.state = LoadState::Ready;
                        if self.view == View::Catalog(view) {
                            self.refilter_catalog(view, cx);
                        }
                    }
                }
                Worker::CatalogRowsFailed {
                    view,
                    save_id,
                    error,
                } => {
                    println!("fm-scoutr: reading {view} of snapshot {save_id} failed: {error}");
                    if Some(save_id) == self.selected_snapshot_id() {
                        let slot = self.catalog_mut(view);
                        if slot.loaded_for == Some(save_id) {
                            slot.state = LoadState::Failed(error);
                        }
                    }
                }
                Worker::ClubProfile {
                    save_id,
                    uid,
                    result,
                } => {
                    if let Some(profile) = self.club_profile.as_mut()
                        && profile.finish_formatted(save_id, uid, result, &self.display_preferences)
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
                        && profile.finish_formatted(save_id, uid, result, &self.display_preferences)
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
                        self.save_preload_source = None;
                        self.dashboard.reset();
                        self.fixtures = fixtures_view::FixturesView::new();
                        if self.squad.chosen_for(&save).is_none() {
                            self.squad = squad_view::SquadView::new();
                        }
                        self.preload_save_tabs(cx);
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
                    self.start_journals_scan();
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
                        self.start_journals_scan();
                    }
                }
                Worker::BulkUndone { save, result } => {
                    self.bulk_running = false;
                    if self.bulk_save.as_ref() == Some(&save) {
                        self.bulk_outcome = Some(result);
                        self.refresh_saves(cx);
                    }
                }
                Worker::LiveProbed(snapshot) => {
                    self.manage.probing_live = false;
                    self.manage.live = Some(snapshot);
                }
                Worker::ManageActionDone(run) => {
                    // Discard late replies after the user cancelled waiting for a stuck action.
                    if self.manage_active_run_id != Some(run.id) {
                        continue;
                    }
                    self.manage_active_run_id = None;
                    let refresh_save = run.applied
                        && matches!(
                            run.action_name.as_str(),
                            "game_save"
                                | "game_save_as"
                                | "game_advance"
                                | "game_continue"
                                | "game_match_play"
                                | "game_holiday_go"
                                | "save_patch"
                                | "save_bulk"
                                | "save_undo"
                        );
                    let refresh_live = run.applied
                        && run.action_name.starts_with("game_")
                        && run.action_name != "game_state";
                    self.manage.record_run(run);
                    if refresh_save {
                        self.refresh_saves(cx);
                    }
                    if refresh_live {
                        self.probe_live_game(cx);
                    }
                }
                Worker::DoctorDone(checks) => {
                    self.manage.doctor_running = false;
                    self.manage.doctor_checks = checks;
                }
                Worker::SetupDone { dry_run, result } => {
                    self.manage.setup_running = false;
                    self.manage.setup_outcome = Some((dry_run, result));
                    if !dry_run {
                        self.start_bridge_doctor(cx);
                    }
                }
                Worker::EditJournals(items) => {
                    self.edit_journals = items;
                }
                Worker::JournalUndone { journal, result } => {
                    self.journal_undo_running = None;
                    self.journal_undo_outcome = Some((journal, result));
                    self.refresh_saves(cx);
                    self.start_journals_scan();
                }
                Worker::DashboardLoaded { save, result } => match result {
                    Ok(data) => self.dashboard.finish(&save, data),
                    Err(err) => self.dashboard.failed(&save, err),
                },
                Worker::FixturesLoaded {
                    save,
                    club_name,
                    upcoming,
                    played,
                    error,
                } => match error {
                    Some(err) => self.fixtures.failed(&save, err),
                    None => self.fixtures.finish(&save, club_name, upcoming, played),
                },
                Worker::FixtureMatchDepth { save, date, stats } => {
                    if self.fixtures.save.as_deref() == Some(save.as_path())
                        && self
                            .fixtures
                            .selected_row()
                            .is_some_and(|row| row.date == date)
                    {
                        self.fixtures.set_match_stats(stats);
                    }
                }
                Worker::PlayerProgressionLoaded {
                    career,
                    uid,
                    result,
                } => {
                    if let Some(prog) = self.player_progression.as_mut()
                        && prog.career == career
                        && prog.uid == uid
                    {
                        prog.load = match result {
                            Ok(points) => ProgressionLoad::Ready(points),
                            Err(err) => ProgressionLoad::Failed(err),
                        };
                    }
                }
                Worker::SquadExtraCounts {
                    save,
                    injured,
                    loaned_out,
                } => {
                    if self
                        .selected_entry()
                        .is_some_and(|entry| entry.path == save)
                    {
                        self.squad_injured_count = injured;
                        self.squad_loaned_out_count = loaned_out;
                    }
                }
                Worker::BackupFolder {
                    save,
                    root,
                    listing,
                } => {
                    self.saves_pane.folder_for(&save, listing, &root);
                }
                Worker::Prunable(listing) => {
                    self.saves_pane.take_prunable(listing);
                }
                Worker::ShortlistImported { names } => {
                    self.shortlist_sync_running = false;
                    self.finish_shortlist_import(names, cx);
                }
            }
        }
        cx.notify();
    }
}
